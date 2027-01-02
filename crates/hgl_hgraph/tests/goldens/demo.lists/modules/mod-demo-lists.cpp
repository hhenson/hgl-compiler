// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-lists.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::lists_hgl::m_
{

namespace n_::readings_hgl
{
// readings(count: i64) -> list<i64> (node), module demo.lists, line 10
struct impl_
{
    static constexpr auto name = "demo.lists::readings";

    static void eval([[maybe_unused]] ::hgraph::In<"count", ::hgraph::TS<::hgraph::Int>> count_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 11 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(count_hgl), 0, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hglrt::list<::hgraph::Int>{});
                return;
            }
            if (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d113_::of_i64_hgl(::hglrt::checked_whole(count_hgl), 0))
            {
                ::hglrt::publish(out_, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict<::hgraph::Int, ::hgraph::Int>{}, ::hglrt::set<::hgraph::Int>{}, ::hglrt::checked_whole(count_hgl)));
                return;
            }
            [[maybe_unused]] ::hglrt::list<::hgraph::Int> made_hgl = ::hglrt::list<::hgraph::Int>{};
            [[maybe_unused]] ::hgraph::Int next_hgl = 0;
            while (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d113_::of_i64_hgl(next_hgl, ::hglrt::checked_whole(count_hgl)))
            {
                ::hglrt::fn_append<::hgraph::Int>(made_hgl, ::hglrt::add__i64_i64(next_hgl, 1));
                next_hgl = ::hglrt::add__i64_i64(next_hgl, 1);
            }
            ::hglrt::publish(out_, made_hgl);
            return;
        }
    }
};
}  // namespace n_::readings_hgl
namespace w_
{
// readings(count: i64) -> list<i64> (node), module demo.lists, line 10
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> readings_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::readings_hgl::impl_>(wiring_, count_hgl);
}
}  // namespace w_

// sum(values: list<i64>) -> i64 (`const fn`), module demo.lists, line 24
::hgraph::Int sum_hgl([[maybe_unused]] const ::hglrt::list<::hgraph::Int>& values_hgl)
{
    [[maybe_unused]] ::hgraph::Int running_hgl = 0;
    for (const ::hgraph::Int& value_hgl : values_hgl)
    {
        running_hgl = ::hglrt::add__i64_i64(running_hgl, value_hgl);
    }
    return running_hgl;
}

// doubled_prices(prices: dict<str, f64>) -> list<f64> (`const fn`), module demo.lists, line 31
::hglrt::list<::hgraph::Float> doubled_prices_hgl([[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Float>& prices_hgl)
{
    return [&]() -> ::hglrt::list<::hgraph::Float> {

::hglrt::list<::hgraph::Float> comprehension_items_00_;
for ([[maybe_unused]] const auto& [key_hgl, price_hgl] : prices_hgl) {

comprehension_items_00_.emplace_back(::hglrt::mul__f64_f64(price_hgl, 2.0));
}
return comprehension_items_00_;
}();
}

// fixed_values() -> list<i64, 2> (`const fn`), module demo.lists, line 35
::std::array<::hgraph::Int, 2> fixed_values_hgl()
{
    return [&]() -> ::std::array<::hgraph::Int, 2> {
const auto comprehension_source_01_ = ::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, 10}, {1, 20}});
::std::vector<::hgraph::Int> comprehension_items_00_;
for ([[maybe_unused]] const auto& [key_hgl, value_hgl] : comprehension_source_01_) {

comprehension_items_00_.emplace_back(value_hgl);
}
if (comprehension_items_00_.size() != ::std::size_t{2}) throw ::std::logic_error("list comprehension extent does not match its result type");
return [&]<::std::size_t... I>(::std::index_sequence<I...>) { return ::std::array<::hgraph::Int, 2>{::std::move(comprehension_items_00_[I])...}; }(::std::make_index_sequence<2>{});
}();
}

// replaced_while_read() -> i64 (`const fn`), module demo.lists, line 38
::hgraph::Int replaced_while_read_hgl()
{
    [[maybe_unused]] ::hglrt::dict<::hgraph::Int, ::hgraph::Int> book_hgl = ::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, 10}, {1, 20}});
    [[maybe_unused]] const ::hglrt::list<::hgraph::Int> seen_hgl = [&]() -> ::hglrt::list<::hgraph::Int> {
const auto comprehension_source_01_ = book_hgl;
::hglrt::list<::hgraph::Int> comprehension_items_00_;
for ([[maybe_unused]] const auto& [key_hgl, value_hgl] : comprehension_source_01_) {

comprehension_items_00_.emplace_back([&]() -> ::hgraph::Int {
    book_hgl = ::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{2, 30}});
    return value_hgl;
}());
}
return comprehension_items_00_;
}();
    return ::hglrt::item(seen_hgl, 0);
}

// price_keys(prices: dict<str, f64>) -> list<str> (`const fn`), module demo.lists, line 47
::hglrt::list<::hgraph::Str> price_keys_hgl([[maybe_unused]] const ::hglrt::dict<::hgraph::Str, ::hgraph::Float>& prices_hgl)
{
    return [&]() -> ::hglrt::list<::hgraph::Str> {

::hglrt::list<::hgraph::Str> comprehension_items_00_;
for ([[maybe_unused]] const auto& [key_hgl, price_hgl] : prices_hgl) {

comprehension_items_00_.emplace_back(key_hgl);
}
return comprehension_items_00_;
}();
}

namespace n_::total_hgl
{
// total(count: i64) -> i64 (graph), module demo.lists, line 51
struct impl_
{
    // The call of `sum` on line 51, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lists:sum";
        static void eval([[maybe_unused]] ::hgraph::In<"values", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::lists_hgl::m_::sum_hgl(::hglrt::checked_whole(values_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::total", call_site_};
        return body_(wiring_, count_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::readings_hgl(wiring_, count_hgl);
        return ::hglrt::shared_node<lifted_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::total_hgl
namespace w_
{
// total(count: i64) -> i64 (graph), module demo.lists, line 51
::hgraph::Port<::hgraph::TS<::hgraph::Int>> total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::total_hgl::impl_::compose(wiring_, count_hgl, call_site_);
}
}  // namespace w_

namespace n_::changes_hgl
{
// changes(values: list<i64>) -> list<i64> (node), module demo.lists, line 54
struct impl_
{
    static constexpr auto name = "demo.lists::changes";

    static void eval([[maybe_unused]] ::hgraph::In<"values", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 55 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::fn_delta_value(values_hgl));
            return;
        }
    }
};
}  // namespace n_::changes_hgl
namespace w_
{
// changes(values: list<i64>) -> list<i64> (node), module demo.lists, line 54
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> changes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::changes_hgl::impl_>(wiring_, values_hgl);
}
}  // namespace w_

namespace n_::changes_of_hgl
{
// changes_of(count: i64) -> list<i64> (graph), module demo.lists, line 58
struct impl_
{
    static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::changes_of", call_site_};
        return body_(wiring_, count_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::readings_hgl(wiring_, count_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::changes_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::changes_of_hgl
namespace w_
{
// changes_of(count: i64) -> list<i64> (graph), module demo.lists, line 58
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> changes_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::changes_of_hgl::impl_::compose(wiring_, count_hgl, call_site_);
}
}  // namespace w_

namespace n_::set_slot_hgl
{
// set_slot(slot: i64, reading: i64) -> list<i64, 2> (node), module demo.lists, line 61
struct impl_
{
    static constexpr auto name = "demo.lists::set_slot";

    static void eval([[maybe_unused]] ::hgraph::In<"slot", ::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::In<"reading", ::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> out_)
    {
        // when, line 62 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::list_delta_of<::std::array<::hgraph::Int, 2>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{::hglrt::checked_whole(slot_hgl), ::hglrt::checked_whole(reading_hgl)}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt));
            return;
        }
    }
};
}  // namespace n_::set_slot_hgl
namespace w_
{
// set_slot(slot: i64, reading: i64) -> list<i64, 2> (node), module demo.lists, line 61
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> set_slot_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::set_slot_hgl::impl_>(wiring_, slot_hgl, reading_hgl);
}
}  // namespace w_

namespace n_::probe_pair_hgl
{
// probe_pair(probe: bool, pair: list<i64, 2>, slot: i64) -> list<bool, 3> (node), module demo.lists, line 66
struct impl_
{
    static constexpr auto name = "demo.lists::probe_pair";

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> probe_hgl, [[maybe_unused]] ::hgraph::In<"pair", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> pair_hgl, [[maybe_unused]] ::hgraph::In<"slot", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive> slot_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> out_)
    {
        // when, line 67 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl))
        {
            ::hglrt::publish(out_, ::std::array<::hgraph::Bool, 3>{::hglrt::fn_valid(pair_hgl), ::hglrt::fn_all_valid(pair_hgl), ::hglrt::fn_valid(::hglrt::child(pair_hgl, ::hglrt::checked_whole(slot_hgl)))});
            return;
        }
    }
};
}  // namespace n_::probe_pair_hgl
namespace w_
{
// probe_pair(probe: bool, pair: list<i64, 2>, slot: i64) -> list<bool, 3> (node), module demo.lists, line 66
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> probe_pair_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::probe_pair_hgl::impl_>(wiring_, probe_hgl, pair_hgl, slot_hgl);
}
}  // namespace w_

namespace n_::observe_hgl
{
// observe(probe: bool, slot: i64, reading: i64, at: i64) -> list<bool, 3> (graph), module demo.lists, line 72
struct impl_
{
    static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> at_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::observe", call_site_};
        return body_(wiring_, probe_hgl, slot_hgl, reading_hgl, at_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> at_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::set_slot_hgl(wiring_, slot_hgl, reading_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::probe_pair_hgl(wiring_, probe_hgl, port_00_, at_hgl);
    }
};
}  // namespace n_::observe_hgl
namespace w_
{
// observe(probe: bool, slot: i64, reading: i64, at: i64) -> list<bool, 3> (graph), module demo.lists, line 72
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> observe_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> at_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::observe_hgl::impl_::compose(wiring_, probe_hgl, slot_hgl, reading_hgl, at_hgl, call_site_);
}
}  // namespace w_

namespace n_::read_slot_hgl
{
// read_slot(pair: list<i64, 2>, slot: i64) -> i64 (node), module demo.lists, line 76
struct impl_
{
    static constexpr auto name = "demo.lists::read_slot";

    static void start([[maybe_unused]] ::hgraph::In<"hgl.designation.input.0", ::hgraph::REF<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_0_)
    {
        ::hglrt::fn_activate(input_observer_0_);
    }

    static void eval([[maybe_unused]] ::hgraph::In<"pair", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl, [[maybe_unused]] ::hgraph::In<"slot", ::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::In<"hgl.designation.input.0", ::hgraph::REF<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_0_, [[maybe_unused]] ::hgraph::In<"hgl.designation.count.0", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_count_0_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        [[maybe_unused]] const bool input_held_0_ = ((input_count_0_.valid() ? static_cast<::hgraph::Int>(input_count_0_.value()) : ::hgraph::Int{0}) - (input_observer_0_.modified() ? 1 : 0)) > 0;
        if (!((::hglrt::fn_is_active(pair_hgl) && ::hglrt::fn_modified(pair_hgl, input_observer_0_, input_held_0_)) || (::hglrt::fn_is_active(slot_hgl) && ::hglrt::ticked(slot_hgl)))) return;
        // when, line 77 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(::hglrt::child(pair_hgl, ::hglrt::checked_whole(slot_hgl))));
            return;
        }
    }
};
}  // namespace n_::read_slot_hgl
namespace w_
{
// read_slot(pair: list<i64, 2>, slot: i64) -> i64 (node), module demo.lists, line 76
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_slot_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::read_slot_hgl::impl_>(wiring_, pair_hgl, slot_hgl, pair_hgl, ::hglrt::DesignationCount<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>::wire(wiring_, pair_hgl));
}
}  // namespace w_

namespace n_::slot_of_hgl
{
// slot_of(slot: i64, reading: i64, at: i64) -> i64 (graph), module demo.lists, line 80
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> at_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::slot_of", call_site_};
        return body_(wiring_, slot_hgl, reading_hgl, at_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> at_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::set_slot_hgl(wiring_, slot_hgl, reading_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::read_slot_hgl(wiring_, port_00_, at_hgl);
    }
};
}  // namespace n_::slot_of_hgl
namespace w_
{
// slot_of(slot: i64, reading: i64, at: i64) -> i64 (graph), module demo.lists, line 80
::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> at_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::slot_of_hgl::impl_::compose(wiring_, slot_hgl, reading_hgl, at_hgl, call_site_);
}
}  // namespace w_

// span(low: i64, high: i64) -> i64 (`const fn`), module demo.lists, line 82
::hgraph::Int span_hgl([[maybe_unused]] ::hgraph::Int low_hgl, [[maybe_unused]] ::hgraph::Int high_hgl)
{
    return ::hglrt::sub__i64_i64(high_hgl, low_hgl);
}

namespace n_::span_of_hgl
{
// span_of(slot: i64, reading: i64) -> i64 (graph), module demo.lists, line 85
struct impl_
{
    // The call of `span` on line 87, lifted (FN-6).
    struct lifted_02_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lists:span";
        static void eval([[maybe_unused]] ::hgraph::In<"low", ::hgraph::TS<::hgraph::Int>> low_hgl, [[maybe_unused]] ::hgraph::In<"high", ::hgraph::TS<::hgraph::Int>> high_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::lists_hgl::m_::span_hgl(::hglrt::checked_whole(low_hgl), ::hglrt::checked_whole(high_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::span_of", call_site_};
        return body_(wiring_, slot_hgl, reading_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl = ::hgl::demo_hgl::lists_hgl::m_::w_::set_slot_hgl(wiring_, slot_hgl, reading_hgl);
        const auto port_00_ = ::hglrt::element_port(pair_hgl, 0);
        const auto port_01_ = ::hglrt::element_port(pair_hgl, 1);
        return ::hglrt::shared_node<lifted_02_>(wiring_, port_00_, port_01_);
    }
};
}  // namespace n_::span_of_hgl
namespace w_
{
// span_of(slot: i64, reading: i64) -> i64 (graph), module demo.lists, line 85
::hgraph::Port<::hgraph::TS<::hgraph::Int>> span_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::span_of_hgl::impl_::compose(wiring_, slot_hgl, reading_hgl, call_site_);
}
}  // namespace w_

namespace n_::set_part_hgl
{
// set_part(first: bool, value: i64) -> tuple<i64, i64> (node), module demo.lists, line 91
struct impl_
{
    static constexpr auto name = "demo.lists::set_part";

    static void eval([[maybe_unused]] ::hgraph::In<"first", ::hgraph::TS<::hgraph::Bool>> first_hgl, [[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> out_)
    {
        // when, line 92 (TIME-3)
        {
            [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int, ::hgraph::Int> only_first_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int, ::hgraph::Int>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Int>>{::hglrt::checked_whole(value_hgl), ::std::nullopt}, ::hglrt::set<::hgraph::Int>{});
            [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int, ::hgraph::Int> only_second_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int, ::hgraph::Int>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Int>>{::std::nullopt, ::hglrt::checked_whole(value_hgl)}, ::hglrt::set<::hgraph::Int>{});
            if (::hglrt::checked_whole(first_hgl))
            {
                ::hglrt::publish(out_, only_first_hgl);
                return;
            }
            ::hglrt::publish(out_, only_second_hgl);
            return;
        }
    }
};
}  // namespace n_::set_part_hgl
namespace w_
{
// set_part(first: bool, value: i64) -> tuple<i64, i64> (node), module demo.lists, line 91
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> set_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::set_part_hgl::impl_>(wiring_, first_hgl, value_hgl);
}
}  // namespace w_

namespace n_::part_validity_hgl
{
// part_validity(probe: bool, parts: tuple<i64, i64>) -> list<bool, 2> (node), module demo.lists, line 100
struct impl_
{
    static constexpr auto name = "demo.lists::part_validity";

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> probe_hgl, [[maybe_unused]] ::hgraph::In<"parts", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> parts_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 2>> out_)
    {
        // when, line 101 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl))
        {
            ::hglrt::publish(out_, ::std::array<::hgraph::Bool, 2>{::hglrt::fn_valid(parts_hgl), ::hglrt::fn_all_valid(parts_hgl)});
            return;
        }
    }
};
}  // namespace n_::part_validity_hgl
namespace w_
{
// part_validity(probe: bool, parts: tuple<i64, i64>) -> list<bool, 2> (node), module demo.lists, line 100
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 2>> part_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> parts_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::part_validity_hgl::impl_>(wiring_, probe_hgl, parts_hgl);
}
}  // namespace w_

namespace n_::observe_parts_hgl
{
// observe_parts(probe: bool, first: bool, value: i64) -> list<bool, 2> (graph), module demo.lists, line 104
struct impl_
{
    static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 2>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::observe_parts", call_site_};
        return body_(wiring_, probe_hgl, first_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 2>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::set_part_hgl(wiring_, first_hgl, value_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::part_validity_hgl(wiring_, probe_hgl, port_00_);
    }
};
}  // namespace n_::observe_parts_hgl
namespace w_
{
// observe_parts(probe: bool, first: bool, value: i64) -> list<bool, 2> (graph), module demo.lists, line 104
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 2>> observe_parts_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::observe_parts_hgl::impl_::compose(wiring_, probe_hgl, first_hgl, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::first_of_hgl
{
// first_of(pair: list<i64, 2>) -> i64 (node), module demo.lists, line 108
struct impl_
{
    static constexpr auto name = "demo.lists::first_of";

    static void start([[maybe_unused]] ::hgraph::In<"hgl.designation.input.0", ::hgraph::REF<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_0_)
    {
        ::hglrt::fn_activate(input_observer_0_);
    }

    static void eval([[maybe_unused]] ::hgraph::In<"pair", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl, [[maybe_unused]] ::hgraph::In<"hgl.designation.input.0", ::hgraph::REF<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_0_, [[maybe_unused]] ::hgraph::In<"hgl.designation.count.0", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_count_0_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        [[maybe_unused]] const bool input_held_0_ = ((input_count_0_.valid() ? static_cast<::hgraph::Int>(input_count_0_.value()) : ::hgraph::Int{0}) - (input_observer_0_.modified() ? 1 : 0)) > 0;
        if (!((::hglrt::fn_is_active(pair_hgl) && ::hglrt::fn_modified(pair_hgl, input_observer_0_, input_held_0_)))) return;
        // when, line 109 (TIME-3)
        if (::hglrt::fn_valid(::hglrt::child(pair_hgl, 0)))
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(::hglrt::child(pair_hgl, 0)));
            return;
        }
    }
};
}  // namespace n_::first_of_hgl
namespace w_
{
// first_of(pair: list<i64, 2>) -> i64 (node), module demo.lists, line 108
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::first_of_hgl::impl_>(wiring_, pair_hgl, pair_hgl, ::hglrt::DesignationCount<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>::wire(wiring_, pair_hgl));
}
}  // namespace w_

namespace n_::first_slot_hgl
{
// first_slot(slot: i64, reading: i64) -> i64 (graph), module demo.lists, line 112
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::first_slot", call_site_};
        return body_(wiring_, slot_hgl, reading_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::set_slot_hgl(wiring_, slot_hgl, reading_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::first_of_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::first_slot_hgl
namespace w_
{
// first_slot(slot: i64, reading: i64) -> i64 (graph), module demo.lists, line 112
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_slot_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::first_slot_hgl::impl_::compose(wiring_, slot_hgl, reading_hgl, call_site_);
}
}  // namespace w_

namespace n_::second_delta_hgl
{
// second_delta(pair: list<i64, 2>) -> bool (node), module demo.lists, line 115
struct impl_
{
    static constexpr auto name = "demo.lists::second_delta";

    static void start([[maybe_unused]] ::hgraph::In<"hgl.designation.input.0", ::hgraph::REF<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_0_)
    {
        ::hglrt::fn_activate(input_observer_0_);
    }

    static void eval([[maybe_unused]] ::hgraph::In<"pair", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl, [[maybe_unused]] ::hgraph::In<"hgl.designation.input.0", ::hgraph::REF<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_0_, [[maybe_unused]] ::hgraph::In<"hgl.designation.count.0", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_count_0_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        [[maybe_unused]] const bool input_held_0_ = ((input_count_0_.valid() ? static_cast<::hgraph::Int>(input_count_0_.value()) : ::hgraph::Int{0}) - (input_observer_0_.modified() ? 1 : 0)) > 0;
        if (!((::hglrt::fn_is_active(pair_hgl) && ::hglrt::fn_modified(pair_hgl, input_observer_0_, input_held_0_)))) return;
        // when, line 116 (TIME-3)
        if (::hglrt::fn_valid(::hglrt::child(pair_hgl, 1)))
        {
            [[maybe_unused]] const ::hglrt::result<::hgraph::Int> change_hgl = ::hglrt::fn_delta_value_checked(::hglrt::child(pair_hgl, 1), input_observer_0_, input_held_0_);
            ::hglrt::publish(out_, ((change_hgl).has_value() && (::hglrt::fn_last_modified(::hglrt::child(pair_hgl, 1))).has_value()));
            return;
        }
    }
};
}  // namespace n_::second_delta_hgl
namespace w_
{
// second_delta(pair: list<i64, 2>) -> bool (node), module demo.lists, line 115
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_delta_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> pair_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::second_delta_hgl::impl_>(wiring_, pair_hgl, pair_hgl, ::hglrt::DesignationCount<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>>::wire(wiring_, pair_hgl));
}
}  // namespace w_

namespace n_::second_changed_hgl
{
// second_changed(slot: i64, reading: i64) -> bool (graph), module demo.lists, line 122
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::second_changed", call_site_};
        return body_(wiring_, slot_hgl, reading_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::set_slot_hgl(wiring_, slot_hgl, reading_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::second_delta_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::second_changed_hgl
namespace w_
{
// second_changed(slot: i64, reading: i64) -> bool (graph), module demo.lists, line 122
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> second_changed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> reading_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::second_changed_hgl::impl_::compose(wiring_, slot_hgl, reading_hgl, call_site_);
}
}  // namespace w_

namespace n_::whole_or_part_hgl
{
// whole_or_part(head: bool, value: i64) -> tuple<i64, i64> (node), module demo.lists, line 126
struct impl_
{
    static constexpr auto name = "demo.lists::whole_or_part";

    static void eval([[maybe_unused]] ::hgraph::In<"head", ::hgraph::TS<::hgraph::Bool>> head_hgl, [[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> out_)
    {
        // when, line 127 (TIME-3)
        {
            if (::hglrt::checked_whole(head_hgl))
            {
                ::hglrt::publish(out_, ::std::tuple<::hgraph::Int, ::hgraph::Int>{::hglrt::checked_whole(value_hgl), 0});
                return;
            }
            [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int, ::hgraph::Int> only_second_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int, ::hgraph::Int>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Int>>{::std::nullopt, ::hglrt::checked_whole(value_hgl)}, ::hglrt::set<::hgraph::Int>{});
            ::hglrt::publish(out_, only_second_hgl);
            return;
        }
    }
};
}  // namespace n_::whole_or_part_hgl
namespace w_
{
// whole_or_part(head: bool, value: i64) -> tuple<i64, i64> (node), module demo.lists, line 126
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> whole_or_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> head_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::whole_or_part_hgl::impl_>(wiring_, head_hgl, value_hgl);
}
}  // namespace w_

namespace n_::part_sum_hgl
{
// part_sum(parts: tuple<i64, i64>) -> i64 (node), module demo.lists, line 134
struct impl_
{
    static constexpr auto name = "demo.lists::part_sum";

    static void eval([[maybe_unused]] ::hgraph::In<"parts", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> parts_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        if (!((::hglrt::fn_is_active(parts_hgl) && ::hglrt::ticked(parts_hgl)))) return;
        // when, line 135 (TIME-3)
        if (::hglrt::fn_all_valid(parts_hgl))
        {
            [[maybe_unused]] const ::std::tuple<::hgraph::Int, ::hgraph::Int> whole_hgl = ::hglrt::checked_whole(parts_hgl);
            ::hglrt::publish(out_, [&] { const ::hgraph::Int argument_00_ = ::hglrt::checked_whole(::hglrt::child<1>(parts_hgl)); const ::hgraph::Int& argument_01_ = ::hglrt::tuple_position<0>(whole_hgl); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }());
            return;
        }
    }
};
}  // namespace n_::part_sum_hgl
namespace w_
{
// part_sum(parts: tuple<i64, i64>) -> i64 (node), module demo.lists, line 134
::hgraph::Port<::hgraph::TS<::hgraph::Int>> part_sum_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> parts_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::part_sum_hgl::impl_>(wiring_, parts_hgl);
}
}  // namespace w_

namespace n_::sum_of_parts_hgl
{
// sum_of_parts(head: bool, value: i64) -> i64 (graph), module demo.lists, line 141
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> head_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::sum_of_parts", call_site_};
        return body_(wiring_, head_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> head_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::whole_or_part_hgl(wiring_, head_hgl, value_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::part_sum_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::sum_of_parts_hgl
namespace w_
{
// sum_of_parts(head: bool, value: i64) -> i64 (graph), module demo.lists, line 141
::hgraph::Port<::hgraph::TS<::hgraph::Int>> sum_of_parts_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> head_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::sum_of_parts_hgl::impl_::compose(wiring_, head_hgl, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::nested_hgl
{
// nested(count: i64) -> list<list<i64>> (node), module demo.lists, line 144
struct impl_
{
    static constexpr auto name = "demo.lists::nested";

    static void eval([[maybe_unused]] ::hgraph::In<"count", ::hgraph::TS<::hgraph::Int>> count_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> out_)
    {
        // when, line 145 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(count_hgl), 0, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}, ::hglrt::list<::hgraph::Int>{}});
                return;
            }
            ::hglrt::publish(out_, ::hglrt::list_delta_of<::hglrt::list<::hglrt::list<::hgraph::Int>>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>({{1, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, ::hglrt::checked_whole(count_hgl)}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt)}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt));
            return;
        }
    }
};
}  // namespace n_::nested_hgl
namespace w_
{
// nested(count: i64) -> list<list<i64>> (node), module demo.lists, line 144
::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> nested_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::nested_hgl::impl_>(wiring_, count_hgl);
}
}  // namespace w_

namespace n_::nested_valid_hgl
{
// nested_valid(values: list<list<i64>>) -> list<bool, 3> (node), module demo.lists, line 151
struct impl_
{
    static constexpr auto name = "demo.lists::nested_valid";

    static void eval([[maybe_unused]] ::hgraph::In<"values", ::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> out_)
    {
        if (!((::hglrt::fn_is_active(values_hgl) && ::hglrt::ticked(values_hgl)))) return;
        // when, line 152 (TIME-3)
        {
            ::hglrt::publish(out_, ::std::array<::hgraph::Bool, 3>{::hglrt::fn_valid(::hglrt::child(values_hgl, 1)), ::hglrt::fn_all_valid(values_hgl), ::hglrt::fn_valid(::hglrt::child(::hglrt::child(values_hgl, 1), 0))});
            return;
        }
    }
};
}  // namespace n_::nested_valid_hgl
namespace w_
{
// nested_valid(values: list<list<i64>>) -> list<bool, 3> (node), module demo.lists, line 151
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> nested_valid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> values_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::nested_valid_hgl::impl_>(wiring_, values_hgl);
}
}  // namespace w_

namespace n_::nested_of_hgl
{
// nested_of(count: i64) -> list<bool, 3> (graph), module demo.lists, line 155
struct impl_
{
    static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::nested_of", call_site_};
        return body_(wiring_, count_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::nested_hgl(wiring_, count_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::nested_valid_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::nested_of_hgl
namespace w_
{
// nested_of(count: i64) -> list<bool, 3> (graph), module demo.lists, line 155
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> nested_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::nested_of_hgl::impl_::compose(wiring_, count_hgl, call_site_);
}
}  // namespace w_

namespace n_::ordered_child_hgl
{
// ordered_child(values: list<list<i64>>) -> bool (node), module demo.lists, line 159
struct impl_
{
    static constexpr auto name = "demo.lists::ordered_child";

    static void eval([[maybe_unused]] ::hgraph::In<"values", ::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        if (!((::hglrt::fn_is_active(values_hgl) && ::hglrt::ticked(values_hgl)))) return;
        // when, line 160 (TIME-3)
        {
            [[maybe_unused]] ::hgraph::Int at_hgl = 0;
            ::hglrt::publish(out_, ::hglrt::fn_valid([&]() { const auto parent_00_ = ::hglrt::child(values_hgl, at_hgl); const ::hgraph::Int index_01_ = [&]() -> ::hgraph::Int {
    at_hgl = 1;
    return 0;
}(); return ::hglrt::child(parent_00_, index_01_); }()));
            return;
        }
    }
};
}  // namespace n_::ordered_child_hgl
namespace w_
{
// ordered_child(values: list<list<i64>>) -> bool (node), module demo.lists, line 159
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> ordered_child_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> values_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::ordered_child_hgl::impl_>(wiring_, values_hgl);
}
}  // namespace w_

namespace n_::ordered_of_hgl
{
// ordered_of(count: i64) -> bool (graph), module demo.lists, line 169
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::ordered_of", call_site_};
        return body_(wiring_, count_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::nested_hgl(wiring_, count_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::ordered_child_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::ordered_of_hgl
namespace w_
{
// ordered_of(count: i64) -> bool (graph), module demo.lists, line 169
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> ordered_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::ordered_of_hgl::impl_::compose(wiring_, count_hgl, call_site_);
}
}  // namespace w_

namespace n_::ordered_row_hgl
{
// ordered_row(values: list<list<i64>>) -> bool (node), module demo.lists, line 172
struct impl_
{
    static constexpr auto name = "demo.lists::ordered_row";

    static void eval([[maybe_unused]] ::hgraph::In<"values", ::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        if (!((::hglrt::fn_is_active(values_hgl) && ::hglrt::ticked(values_hgl)))) return;
        // when, line 173 (TIME-3)
        {
            [[maybe_unused]] ::hgraph::Int at_hgl = 0;
            ::hglrt::publish(out_, ::hglrt::fn_valid([&]() { const auto parent_02_ = [&]() { const auto& parent_00_ = values_hgl; const ::hgraph::Int index_01_ = [&]() -> ::hgraph::Int {
    at_hgl = 1;
    return 0;
}(); return ::hglrt::child(parent_00_, index_01_); }(); const ::hgraph::Int index_03_ = at_hgl; return ::hglrt::child(parent_02_, index_03_); }()));
            return;
        }
    }
};
}  // namespace n_::ordered_row_hgl
namespace w_
{
// ordered_row(values: list<list<i64>>) -> bool (node), module demo.lists, line 172
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> ordered_row_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> values_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::ordered_row_hgl::impl_>(wiring_, values_hgl);
}
}  // namespace w_

namespace n_::ordered_row_of_hgl
{
// ordered_row_of(count: i64) -> bool (graph), module demo.lists, line 182
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::ordered_row_of", call_site_};
        return body_(wiring_, count_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::nested_hgl(wiring_, count_hgl);
        return ::hgl::demo_hgl::lists_hgl::m_::w_::ordered_row_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::ordered_row_of_hgl
namespace w_
{
// ordered_row_of(count: i64) -> bool (graph), module demo.lists, line 182
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> ordered_row_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> count_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::ordered_row_of_hgl::impl_::compose(wiring_, count_hgl, call_site_);
}
}  // namespace w_

namespace n_::shifted_pair_hgl
{
// shifted_pair(trigger: i64, const first: i64) -> list<i64, 2> (node), module demo.lists, line 186
struct impl_
{
    static constexpr auto name = "demo.lists::shifted_pair";

    static void eval([[maybe_unused]] ::hgraph::In<"trigger", ::hgraph::TS<::hgraph::Int>> trigger_hgl, [[maybe_unused]] ::hgraph::Scalar<"first", ::hgraph::Int> first_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> out_)
    {
        // when, line 187 (TIME-3)
        {
            ::hglrt::publish(out_, ::std::array<::hgraph::Int, 2>{first_hgl.value(), ::hglrt::add__i64_i64(first_hgl.value(), 10)});
            return;
        }
    }
};
}  // namespace n_::shifted_pair_hgl
namespace w_
{
// shifted_pair(trigger: i64, const first: i64) -> list<i64, 2> (node), module demo.lists, line 186
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>> shifted_pair_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::hgraph::Int first_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::shifted_pair_hgl::impl_>(wiring_, trigger_hgl, first_hgl);
}
}  // namespace w_

namespace n_::ordered_port_hgl
{
// ordered_port(trigger: i64) -> i64 (graph), module demo.lists, line 190
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::ordered_port", call_site_};
        return body_(wiring_, trigger_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] ::hgraph::Int at_hgl = 0;
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::shifted_pair_hgl(wiring_, trigger_hgl, at_hgl);
        const auto list_01_ = port_00_;
        const ::hgraph::Int index_02_ = [&]() -> ::hgraph::Int {
            at_hgl = 1;
            return 0;
        }();
        return ::hglrt::element_port(list_01_, index_02_);
    }
};
}  // namespace n_::ordered_port_hgl
namespace w_
{
// ordered_port(trigger: i64) -> i64 (graph), module demo.lists, line 190
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ordered_port_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::ordered_port_hgl::impl_::compose(wiring_, trigger_hgl, call_site_);
}
}  // namespace w_

namespace n_::ordered_connection_hgl
{
// ordered_connection(trigger: i64) -> i64 (graph), module demo.lists, line 200
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::ordered_connection", call_site_};
        return body_(wiring_, trigger_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] ::hgraph::Int at_hgl = 0;
        const auto argument_00_ = trigger_hgl;
        const ::hgraph::Int argument_01_ = [&]() -> ::hgraph::Int {
            at_hgl = 1;
            return at_hgl;
        }();
        const auto port_02_ = ::hgl::demo_hgl::lists_hgl::m_::w_::shifted_pair_hgl(wiring_, argument_00_, argument_01_);
        const auto list_03_ = port_02_;
        const ::hgraph::Int index_04_ = at_hgl;
        return ::hglrt::element_port(list_03_, index_04_);
    }
};
}  // namespace n_::ordered_connection_hgl
namespace w_
{
// ordered_connection(trigger: i64) -> i64 (graph), module demo.lists, line 200
::hgraph::Port<::hgraph::TS<::hgraph::Int>> ordered_connection_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> trigger_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::ordered_connection_hgl::impl_::compose(wiring_, trigger_hgl, call_site_);
}
}  // namespace w_

namespace n_::relay_hgl
{
// relay(values: list<i64>) -> list<i64> (node), module demo.lists, line 209
struct impl_
{
    static constexpr auto name = "demo.lists::relay";

    static void eval([[maybe_unused]] ::hgraph::In<"values", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> out_)
    {
        // when, line 210 (TIME-3)
        {
            ::hglrt::pass_on(out_, values_hgl, ::std::source_location::current());
            return;
        }
    }
};
}  // namespace n_::relay_hgl
namespace w_
{
// relay(values: list<i64>) -> list<i64> (node), module demo.lists, line 209
::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> relay_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::relay_hgl::impl_>(wiring_, values_hgl);
}
}  // namespace w_

namespace n_::first_reading_hgl
{
// first_reading(values: list<i64>) -> i64 (graph), module demo.lists, line 268
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::first_reading", call_site_};
        return body_(wiring_, values_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::element_port(values_hgl, 0);
    }
};
}  // namespace n_::first_reading_hgl
namespace w_
{
// first_reading(values: list<i64>) -> i64 (graph), module demo.lists, line 268
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_reading_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::first_reading_hgl::impl_::compose(wiring_, values_hgl, call_site_);
}
}  // namespace w_

namespace n_::third_relayed_hgl
{
// third_relayed(values: list<i64>) -> i64 (graph), module demo.lists, line 270
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::third_relayed", call_site_};
        return body_(wiring_, values_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lists_hgl::m_::w_::relay_hgl(wiring_, values_hgl);
        return ::hglrt::element_port(port_00_, 2);
    }
};
}  // namespace n_::third_relayed_hgl
namespace w_
{
// third_relayed(values: list<i64>) -> i64 (graph), module demo.lists, line 270
::hgraph::Port<::hgraph::TS<::hgraph::Int>> third_relayed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> values_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::third_relayed_hgl::impl_::compose(wiring_, values_hgl, call_site_);
}
}  // namespace w_

namespace n_::relay_rows_hgl
{
// relay_rows(rows: list<list<i64>>) -> list<list<i64>> (node), module demo.lists, line 279
struct impl_
{
    static constexpr auto name = "demo.lists::relay_rows";

    static void eval([[maybe_unused]] ::hgraph::In<"rows", ::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> rows_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> out_)
    {
        if (!((::hglrt::fn_is_active(rows_hgl) && ::hglrt::ticked(rows_hgl)))) return;
        // when, line 280 (TIME-3)
        {
            ::hglrt::pass_on(out_, rows_hgl, ::std::source_location::current());
            return;
        }
    }
};
}  // namespace n_::relay_rows_hgl
namespace w_
{
// relay_rows(rows: list<list<i64>>) -> list<list<i64>> (node), module demo.lists, line 279
::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> relay_rows_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> rows_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lists_hgl::m_::n_::relay_rows_hgl::impl_>(wiring_, rows_hgl);
}
}  // namespace w_

// total_rows(rows: list<list<i64>>) -> i64 (`const fn`), module demo.lists, line 283
::hgraph::Int total_rows_hgl([[maybe_unused]] const ::hglrt::list<::hglrt::list<::hgraph::Int>>& rows_hgl)
{
    [[maybe_unused]] ::hgraph::Int running_hgl = 0;
    for (const ::hglrt::list<::hgraph::Int>& row_hgl : rows_hgl)
    {
        for (const ::hgraph::Int& value_hgl : row_hgl)
        {
            running_hgl = ::hglrt::add__i64_i64(running_hgl, value_hgl);
        }
    }
    return running_hgl;
}

namespace n_::rows_total_hgl
{
// rows_total(rows: list<list<i64>>) -> i64 (graph), module demo.lists, line 291
struct impl_
{
    // The call of `total_rows` on line 291, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lists:total_rows";
        static void eval([[maybe_unused]] ::hgraph::In<"rows", ::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> rows_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::lists_hgl::m_::total_rows_hgl(::hglrt::checked_whole(rows_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> rows_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lists::rows_total", call_site_};
        return body_(wiring_, rows_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> rows_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<lifted_00_>(wiring_, rows_hgl);
    }
};
}  // namespace n_::rows_total_hgl
namespace w_
{
// rows_total(rows: list<list<i64>>) -> i64 (graph), module demo.lists, line 291
::hgraph::Port<::hgraph::TS<::hgraph::Int>> rows_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> rows_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lists_hgl::m_::n_::rows_total_hgl::impl_::compose(wiring_, rows_hgl, call_site_);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::lists_hgl::m_

namespace hgl::demo_hgl::lists_hgl::m_::t_
{

void published_whole_and_by_delta_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 0, 3, ::hglrt::neg__i64(1), ::hglrt::neg__i64(5)}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lists_hgl::m_::w_::total_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{0, ::std::nullopt, 6, 3, 0};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = ::hglrt::testing::evaluate<::hglrt::list<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{2, 1}, start_));
        const auto port_05_ = ::hgl::demo_hgl::lists_hgl::m_::w_::changes_of_hgl(wiring_, input_04_);
        struct held_06_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::list<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::list<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_07_ = port_05_;
        ::hgraph::wire<held_06_>(wiring_, result_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1i64_1_1hgl(wiring_, result_07_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_09_ = ::hglrt::testing::Dense<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, 1}, {1, 2}}), ::hglrt::set<::hgraph::Int>{}, 2)}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, 1}}), ::hglrt::set<::hgraph::Int>{1}, 1)}};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
}

void fixed_list_children_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_015_ = ::hglrt::testing::evaluate<::std::array<::hgraph::Bool, 3>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 0, 1};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 3, 8};
        const auto trace_06_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 1, 1};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_07_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_06_, start_));
        const auto argument_08_ = input_01_;
        const auto argument_09_ = input_03_;
        const auto argument_010_ = input_05_;
        const auto argument_011_ = input_07_;
        const auto port_012_ = ::hgl::demo_hgl::lists_hgl::m_::w_::observe_hgl(wiring_, argument_08_, argument_09_, argument_010_, argument_011_);
        struct held_013_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::array<::hgraph::Bool, 3>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::array<::hgraph::Bool, 3>>(now_, ::std::move(whole_));
            }
        };
        const auto result_014_ = port_012_;
        ::hgraph::wire<held_013_>(wiring_, result_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1bool_1_13_1_1hgl(wiring_, result_014_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_016_ = ::hglrt::testing::Dense<::std::array<::hgraph::Bool, 3>>{::hglrt::testing::Cell<::std::array<::hgraph::Bool, 3>>{::hglrt::testing::Whole<::std::array<::hgraph::Bool, 3>>{::std::array<::hgraph::Bool, 3>{false, false, false}}}, ::hglrt::testing::Cell<::std::array<::hgraph::Bool, 3>>{::hglrt::testing::Whole<::std::array<::hgraph::Bool, 3>>{::std::array<::hgraph::Bool, 3>{true, false, false}}}, ::hglrt::testing::Cell<::std::array<::hgraph::Bool, 3>>{::hglrt::testing::Whole<::std::array<::hgraph::Bool, 3>>{::std::array<::hgraph::Bool, 3>{true, true, true}}}};
        ::hglrt::testing::expect_same(left_015_, right_016_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_024_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_017_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1, ::std::nullopt, 0};
        const auto trace_019_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 8, ::std::nullopt, 4};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_018_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_017_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_020_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_019_, start_));
        const auto argument_021_ = input_018_;
        const auto argument_022_ = input_020_;
        const auto port_023_ = ::hgl::demo_hgl::lists_hgl::m_::w_::span_of_hgl(wiring_, argument_021_, argument_022_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_023_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_025_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 5, ::std::nullopt, 4};
        ::hglrt::testing::expect_same(left_024_, right_025_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_036_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_026_ = ::hglrt::testing::Dense<::hgraph::Int>{0};
        const auto trace_028_ = ::hglrt::testing::Dense<::hgraph::Int>{3};
        const auto trace_030_ = ::hglrt::testing::Dense<::hgraph::Int>{0};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_027_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_026_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_029_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_028_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_031_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_030_, start_));
        const auto argument_032_ = input_027_;
        const auto argument_033_ = input_029_;
        const auto argument_034_ = input_031_;
        const auto port_035_ = ::hgl::demo_hgl::lists_hgl::m_::w_::slot_of_hgl(wiring_, argument_032_, argument_033_, argument_034_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_035_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_037_ = ::hglrt::testing::Dense<::hgraph::Int>{3};
        ::hglrt::testing::expect_same(left_036_, right_037_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.unset_read", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_038_ = ::hglrt::testing::Dense<::hgraph::Int>{0, ::std::nullopt};
        const auto trace_040_ = ::hglrt::testing::Dense<::hgraph::Int>{3, ::std::nullopt};
        const auto trace_042_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_039_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_038_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_041_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_040_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_043_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_042_, start_));
        const auto argument_044_ = input_039_;
        const auto argument_045_ = input_041_;
        const auto argument_046_ = input_043_;
        const auto port_047_ = ::hgl::demo_hgl::lists_hgl::m_::w_::slot_of_hgl(wiring_, argument_044_, argument_045_, argument_046_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_047_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.index_out_of_range", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_048_ = ::hglrt::testing::Dense<::hgraph::Int>{0};
        const auto trace_050_ = ::hglrt::testing::Dense<::hgraph::Int>{3};
        const auto trace_052_ = ::hglrt::testing::Dense<::hgraph::Int>{2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_049_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_048_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_051_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_050_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_053_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_052_, start_));
        const auto argument_054_ = input_049_;
        const auto argument_055_ = input_051_;
        const auto argument_056_ = input_053_;
        const auto port_057_ = ::hgl::demo_hgl::lists_hgl::m_::w_::slot_of_hgl(wiring_, argument_054_, argument_055_, argument_056_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_057_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
}

void children_named_in_a_hook_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 0};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 3};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::lists_hgl::m_::w_::first_slot_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 3};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_016_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1, 0};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 8, 4};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const auto argument_013_ = input_010_;
        const auto argument_014_ = input_012_;
        const auto port_015_ = ::hgl::demo_hgl::lists_hgl::m_::w_::second_changed_hgl(wiring_, argument_013_, argument_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_017_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, false};
        ::hglrt::testing::expect_same(left_016_, right_017_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_025_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_018_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_020_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 8};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_019_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_018_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_021_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_020_, start_));
        const auto argument_022_ = input_019_;
        const auto argument_023_ = input_021_;
        const auto port_024_ = ::hgl::demo_hgl::lists_hgl::m_::w_::sum_of_parts_hgl(wiring_, argument_022_, argument_023_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_024_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_026_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 11};
        ::hglrt::testing::expect_same(left_025_, right_026_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_031_ = ::hglrt::testing::evaluate<::std::array<::hgraph::Bool, 3>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_027_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 7}, start_));
        const auto port_028_ = ::hgl::demo_hgl::lists_hgl::m_::w_::nested_of_hgl(wiring_, input_027_);
        struct held_029_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 3>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::array<::hgraph::Bool, 3>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::array<::hgraph::Bool, 3>>(now_, ::std::move(whole_));
            }
        };
        const auto result_030_ = port_028_;
        ::hgraph::wire<held_029_>(wiring_, result_030_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1bool_1_13_1_1hgl(wiring_, result_030_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_032_ = ::hglrt::testing::Dense<::std::array<::hgraph::Bool, 3>>{::hglrt::testing::Cell<::std::array<::hgraph::Bool, 3>>{::hglrt::testing::Whole<::std::array<::hgraph::Bool, 3>>{::std::array<::hgraph::Bool, 3>{true, true, false}}}, ::hglrt::testing::Cell<::std::array<::hgraph::Bool, 3>>{::hglrt::testing::Whole<::std::array<::hgraph::Bool, 3>>{::std::array<::hgraph::Bool, 3>{true, true, true}}}};
        ::hglrt::testing::expect_same(left_031_, right_032_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_035_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_033_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0}, start_));
        const auto port_034_ = ::hgl::demo_hgl::lists_hgl::m_::w_::ordered_of_hgl(wiring_, input_033_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_034_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_036_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        ::hglrt::testing::expect_same(left_035_, right_036_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_039_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_037_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{5}, start_));
        const auto port_038_ = ::hgl::demo_hgl::lists_hgl::m_::w_::ordered_port_hgl(wiring_, input_037_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_038_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_040_ = ::hglrt::testing::Dense<::hgraph::Int>{0};
        ::hglrt::testing::expect_same(left_039_, right_040_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_043_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_041_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0}, start_));
        const auto port_042_ = ::hgl::demo_hgl::lists_hgl::m_::w_::ordered_row_of_hgl(wiring_, input_041_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_042_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_044_ = ::hglrt::testing::Dense<::hgraph::Bool>{false};
        ::hglrt::testing::expect_same(left_043_, right_044_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_047_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_045_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{5}, start_));
        const auto port_046_ = ::hgl::demo_hgl::lists_hgl::m_::w_::ordered_connection_hgl(wiring_, input_045_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_046_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_048_ = ::hglrt::testing::Dense<::hgraph::Int>{11};
        ::hglrt::testing::expect_same(left_047_, right_048_);
    }();
}

void tuple_positions_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_012_ = ::hglrt::testing::evaluate<::std::array<::hgraph::Bool, 2>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, false};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 3, 8};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::lists_hgl::m_::w_::observe_parts_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        struct held_010_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::TS<::hgraph::Bool>, 2>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::array<::hgraph::Bool, 2>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::array<::hgraph::Bool, 2>>(now_, ::std::move(whole_));
            }
        };
        const auto result_011_ = port_09_;
        ::hgraph::wire<held_010_>(wiring_, result_011_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1bool_1_12_1_1hgl(wiring_, result_011_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_013_ = ::hglrt::testing::Dense<::std::array<::hgraph::Bool, 2>>{::hglrt::testing::Cell<::std::array<::hgraph::Bool, 2>>{::hglrt::testing::Whole<::std::array<::hgraph::Bool, 2>>{::std::array<::hgraph::Bool, 2>{false, false}}}, ::hglrt::testing::Cell<::std::array<::hgraph::Bool, 2>>{::hglrt::testing::Whole<::std::array<::hgraph::Bool, 2>>{::std::array<::hgraph::Bool, 2>{true, false}}}, ::hglrt::testing::Cell<::std::array<::hgraph::Bool, 2>>{::hglrt::testing::Whole<::std::array<::hgraph::Bool, 2>>{::std::array<::hgraph::Bool, 2>{true, true}}}};
        ::hglrt::testing::expect_same(left_012_, right_013_);
    }();
}

void a_list_input_replays_its_cells_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::list<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1, 2}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{2, 3}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt)}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{5}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lists_hgl::m_::w_::relay_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::list<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::list<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1i64_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1, 2}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1, 2, 3}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, 5}}), ::hglrt::set<::hgraph::Int>{1, 2}, 1)}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_growing_list_child_is_wired_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{2, 3}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{4}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lists_hgl::m_::w_::first_reading_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2, ::std::nullopt, 4};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1, 2, 3}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}}}, ::hglrt::testing::Cell<::hglrt::list<::hgraph::Int>>{::hglrt::testing::Whole<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{5, 6, 7}}}}, start_));
        const auto port_05_ = ::hgl::demo_hgl::lists_hgl::m_::w_::third_relayed_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{3, ::std::nullopt, 7};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void a_list_of_lists_is_replayed_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1list_1i64_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::testing::Cell<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::testing::Whole<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}, ::hglrt::list<::hgraph::Int>{2, 3}}}}, ::hglrt::testing::Cell<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::testing::Whole<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{4}}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lists_hgl::m_::w_::rows_total_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{6, 4};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = ::hglrt::testing::evaluate<::hglrt::list<::hglrt::list<::hgraph::Int>>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1list_1i64_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::testing::Cell<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::testing::Whole<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}, ::hglrt::list<::hgraph::Int>{2, 3}}}}, ::hglrt::testing::Cell<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::hglrt::list<::hglrt::list<::hgraph::Int>>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>({{1, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{2, 9}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt)}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt)}, ::hglrt::testing::Cell<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::testing::Whole<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{4}}}}}, start_));
        const auto port_05_ = ::hgl::demo_hgl::lists_hgl::m_::w_::relay_rows_hgl(wiring_, input_04_);
        struct held_06_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::list<::hglrt::list<::hgraph::Int>>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::list<::hglrt::list<::hgraph::Int>>>(now_, ::std::move(whole_));
            }
        };
        const auto result_07_ = port_05_;
        ::hgraph::wire<held_06_>(wiring_, result_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1list_1i64_1_1_1hgl(wiring_, result_07_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_09_ = ::hglrt::testing::Dense<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::testing::Cell<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::testing::Whole<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}, ::hglrt::list<::hgraph::Int>{2, 3}}}}, ::hglrt::testing::Cell<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::testing::Whole<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::hglrt::list<::hglrt::list<::hgraph::Int>>{::hglrt::list<::hgraph::Int>{1}, ::hglrt::list<::hgraph::Int>{2, 3, 9}}}}, ::hglrt::testing::Cell<::hglrt::list<::hglrt::list<::hgraph::Int>>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::hglrt::list<::hglrt::list<::hgraph::Int>>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>({{0, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, 4}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt)}}), ::hglrt::set<::hgraph::Int>{1}, 1)}};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
}

}  // namespace hgl::demo_hgl::lists_hgl::m_::t_
