// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-structs.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::structs_hgl::m_
{

namespace n_::update_quote_hgl
{
// update_quote(is_bid: bool, price: i64) -> MarketQuote (node), module demo.structs, line 13
struct impl_
{
    static constexpr auto name = "demo.structs::update_quote";

    static void eval([[maybe_unused]] ::hgraph::In<"is_bid", ::hgraph::TS<::hgraph::Bool>> is_bid_hgl, [[maybe_unused]] ::hgraph::In<"price", ::hgraph::TS<::hgraph::Int>> price_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> out_)
    {
        // when, line 14 (TIME-3)
        {
            if (::hglrt::checked_whole(is_bid_hgl))
            {
                ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl{::hglrt::checked_whole(price_hgl), ::std::nullopt, {}});
                return;
            }
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl{::std::nullopt, ::hglrt::checked_whole(price_hgl), {}});
            return;
        }
    }
};
}  // namespace n_::update_quote_hgl
namespace w_
{
// update_quote(is_bid: bool, price: i64) -> MarketQuote (node), module demo.structs, line 13
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> update_quote_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> is_bid_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> price_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::update_quote_hgl::impl_>(wiring_, is_bid_hgl, price_hgl);
}
}  // namespace w_

namespace n_::whole_quote_hgl
{
// whole_quote(bid: i64, ask: i64) -> atomic<MarketQuote> (node), module demo.structs, line 20
struct impl_
{
    static constexpr auto name = "demo.structs::whole_quote";

    static void eval([[maybe_unused]] ::hgraph::In<"bid", ::hgraph::TS<::hgraph::Int>> bid_hgl, [[maybe_unused]] ::hgraph::In<"ask", ::hgraph::TS<::hgraph::Int>> ask_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> out_)
    {
        // when, line 21 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{::hglrt::checked_whole(bid_hgl), ::hglrt::checked_whole(ask_hgl)});
            return;
        }
    }
};
}  // namespace n_::whole_quote_hgl
namespace w_
{
// whole_quote(bid: i64, ask: i64) -> atomic<MarketQuote> (node), module demo.structs, line 20
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> whole_quote_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> ask_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::whole_quote_hgl::impl_>(wiring_, bid_hgl, ask_hgl);
}
}  // namespace w_

namespace n_::set_one_part_hgl
{
// set_one_part(first: bool, value: i64) -> tuple<i64, i64> (node), module demo.structs, line 26
struct impl_
{
    static constexpr auto name = "demo.structs::set_one_part";

    static void eval([[maybe_unused]] ::hgraph::In<"first", ::hgraph::TS<::hgraph::Bool>> first_hgl, [[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> out_)
    {
        // when, line 27 (TIME-3)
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
}  // namespace n_::set_one_part_hgl
namespace w_
{
// set_one_part(first: bool, value: i64) -> tuple<i64, i64> (node), module demo.structs, line 26
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> set_one_part_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::set_one_part_hgl::impl_>(wiring_, first_hgl, value_hgl);
}
}  // namespace w_

namespace n_::part_validity_hgl
{
// part_validity(probe: bool, parts: tuple<i64, i64>) -> tuple<bool, bool> (node), module demo.structs, line 35
struct impl_
{
    static constexpr auto name = "demo.structs::part_validity";

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> probe_hgl, [[maybe_unused]] ::hgraph::In<"parts", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> parts_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> out_)
    {
        // when, line 36 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl))
        {
            ::hglrt::publish(out_, ::std::tuple<::hgraph::Bool, ::hgraph::Bool>{::hglrt::fn_valid(parts_hgl), ::hglrt::fn_all_valid(parts_hgl)});
            return;
        }
    }
};
}  // namespace n_::part_validity_hgl
namespace w_
{
// part_validity(probe: bool, parts: tuple<i64, i64>) -> tuple<bool, bool> (node), module demo.structs, line 35
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> part_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> parts_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::part_validity_hgl::impl_>(wiring_, probe_hgl, parts_hgl);
}
}  // namespace w_

namespace n_::observe_part_validity_hgl
{
// observe_part_validity(probe: bool, first: bool, value: i64) -> tuple<bool, bool> (graph), module demo.structs, line 39
struct impl_
{
    static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::observe_part_validity", call_site_};
        return body_(wiring_, probe_hgl, first_hgl, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::structs_hgl::m_::w_::set_one_part_hgl(wiring_, first_hgl, value_hgl);
        return ::hgl::demo_hgl::structs_hgl::m_::w_::part_validity_hgl(wiring_, probe_hgl, port_00_);
    }
};
}  // namespace n_::observe_part_validity_hgl
namespace w_
{
// observe_part_validity(probe: bool, first: bool, value: i64) -> tuple<bool, bool> (graph), module demo.structs, line 39
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> observe_part_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::observe_part_validity_hgl::impl_::compose(wiring_, probe_hgl, first_hgl, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::write_bid_hgl
{
// write_bid(bid: i64) -> NotedQuote (node), module demo.structs, line 55
struct impl_
{
    static constexpr auto name = "demo.structs::write_bid";

    static void eval([[maybe_unused]] ::hgraph::In<"bid", ::hgraph::TS<::hgraph::Int>> bid_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>> out_)
    {
        // when, line 56 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl{::hglrt::checked_whole(bid_hgl), ::std::nullopt, {}});
            return;
        }
    }
};
}  // namespace n_::write_bid_hgl
namespace w_
{
// write_bid(bid: i64) -> NotedQuote (node), module demo.structs, line 55
::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>> write_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::write_bid_hgl::impl_>(wiring_, bid_hgl);
}
}  // namespace w_

// note_is_null(quote: NotedQuote) -> bool (`const fn`), module demo.structs, line 59
::hgraph::Bool note_is_null_hgl([[maybe_unused]] const ::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl& quote_hgl)
{
    return (!((quote_hgl).note_hgl).has_value());
}

namespace n_::read_noted_quote_hgl
{
// read_noted_quote(probe: bool, quote: NotedQuote) -> tuple<bool, bool, bool> (node), module demo.structs, line 61
struct impl_
{
    static constexpr auto name = "demo.structs::read_noted_quote";

    static void eval([[maybe_unused]] ::hgraph::In<"probe", ::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::In<"quote", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>, ::hgraph::InputActivity::Passive> quote_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"2", ::hgraph::TS<::hgraph::Bool>>>> out_)
    {
        // when, line 62 (TIME-3)
        if (::hglrt::fn_modified(probe_hgl) && ::hglrt::fn_all_valid(quote_hgl))
        {
            ::hglrt::publish(out_, ::std::tuple<::hgraph::Bool, ::hgraph::Bool, ::hgraph::Bool>{::hglrt::fn_all_valid(quote_hgl), ::hgl::demo_hgl::structs_hgl::m_::note_is_null_hgl(::hglrt::checked_whole(quote_hgl)), ::hglrt::fn_valid(::hglrt::child<1>(quote_hgl))});
            return;
        }
    }
};
}  // namespace n_::read_noted_quote_hgl
namespace w_
{
// read_noted_quote(probe: bool, quote: NotedQuote) -> tuple<bool, bool, bool> (node), module demo.structs, line 61
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"2", ::hgraph::TS<::hgraph::Bool>>>> read_noted_quote_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>> quote_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::read_noted_quote_hgl::impl_>(wiring_, probe_hgl, quote_hgl);
}
}  // namespace w_

namespace n_::observe_noted_quote_hgl
{
// observe_noted_quote(probe: bool, bid: i64) -> tuple<bool, bool, bool> (graph), module demo.structs, line 67
struct impl_
{
    static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"2", ::hgraph::TS<::hgraph::Bool>>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::observe_noted_quote", call_site_};
        return body_(wiring_, probe_hgl, bid_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"2", ::hgraph::TS<::hgraph::Bool>>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::structs_hgl::m_::w_::write_bid_hgl(wiring_, bid_hgl);
        return ::hgl::demo_hgl::structs_hgl::m_::w_::read_noted_quote_hgl(wiring_, probe_hgl, port_00_);
    }
};
}  // namespace n_::observe_noted_quote_hgl
namespace w_
{
// observe_noted_quote(probe: bool, bid: i64) -> tuple<bool, bool, bool> (graph), module demo.structs, line 67
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"2", ::hgraph::TS<::hgraph::Bool>>>> observe_noted_quote_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> probe_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::observe_noted_quote_hgl::impl_::compose(wiring_, probe_hgl, bid_hgl, call_site_);
}
}  // namespace w_

namespace n_::relay_pair_hgl
{
// relay_pair(pair: tuple<i64, str>) -> tuple<i64, str> (node), module demo.structs, line 77
struct impl_
{
    static constexpr auto name = "demo.structs::relay_pair";

    static void eval([[maybe_unused]] ::hgraph::In<"pair", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> pair_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> out_)
    {
        if (!((::hglrt::fn_is_active(pair_hgl) && ::hglrt::ticked(pair_hgl)))) return;
        // when, line 78 (TIME-3)
        if (::hglrt::fn_all_valid(pair_hgl))
        {
            ::hglrt::pass_on(out_, pair_hgl, ::std::source_location::current());
            return;
        }
    }
};
}  // namespace n_::relay_pair_hgl
namespace w_
{
// relay_pair(pair: tuple<i64, str>) -> tuple<i64, str> (node), module demo.structs, line 77
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> relay_pair_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> pair_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::relay_pair_hgl::impl_>(wiring_, pair_hgl);
}
}  // namespace w_

namespace n_::make_outer_hgl
{
// make_outer(size: i64) -> Outer (node), module demo.structs, line 95
struct impl_
{
    static constexpr auto name = "demo.structs::make_outer";

    static void eval([[maybe_unused]] ::hgraph::In<"size", ::hgraph::TS<::hgraph::Int>> size_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> out_)
    {
        // when, line 97 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(size_hgl), 1, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::Outer_hgl{::hgl::demo_hgl::structs_hgl::m_::Inner_hgl{1, 2}, ::hglrt::checked_whole(size_hgl)});
                return;
            }
            ::hglrt::publish(::hglrt::child<1>(out_), ::hglrt::checked_whole(size_hgl));
            ::hglrt::publish(::hglrt::child<1>(::hglrt::child<0>(out_)), ::hglrt::mul__i64_i64(::hglrt::checked_whole(size_hgl), 10));
        }
    }
};
}  // namespace n_::make_outer_hgl
namespace w_
{
// make_outer(size: i64) -> Outer (node), module demo.structs, line 95
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> make_outer_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> size_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::make_outer_hgl::impl_>(wiring_, size_hgl);
}
}  // namespace w_

namespace n_::read_outer_hgl
{
// read_outer(outer: Outer) -> i64 (node), module demo.structs, line 104
struct impl_
{
    static constexpr auto name = "demo.structs::read_outer";

    static void eval([[maybe_unused]] ::hgraph::In<"outer", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> outer_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        if (!((::hglrt::fn_is_active(outer_hgl) && ::hglrt::ticked(outer_hgl)))) return;
        // when, line 105 (TIME-3)
        if (::hglrt::fn_all_valid(outer_hgl) && ::hglrt::fn_all_valid(::hglrt::child<0>(outer_hgl)))
        {
            [[maybe_unused]] const ::hgl::demo_hgl::structs_hgl::m_::Outer_hgl whole_hgl = ::hglrt::checked_whole(outer_hgl);
            if (::hglrt::fn_modified(::hglrt::child<1>(::hglrt::child<0>(outer_hgl))))
            {
                ::hglrt::publish(out_, ::hglrt::add__i64_i64(((whole_hgl).inner_hgl).high_hgl, ::hglrt::checked_whole(::hglrt::child<1>(outer_hgl))));
                return;
            }
            ::hglrt::publish(out_, ::hglrt::checked_whole(::hglrt::child<0>(::hglrt::child<0>(outer_hgl))));
            return;
        }
    }
};
}  // namespace n_::read_outer_hgl
namespace w_
{
// read_outer(outer: Outer) -> i64 (node), module demo.structs, line 104
::hgraph::Port<::hgraph::TS<::hgraph::Int>> read_outer_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> outer_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::read_outer_hgl::impl_>(wiring_, outer_hgl);
}
}  // namespace w_

namespace n_::outer_ticks_hgl
{
// outer_ticks(size: i64) -> i64 (graph), module demo.structs, line 112
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> size_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::outer_ticks", call_site_};
        return body_(wiring_, size_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> size_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::structs_hgl::m_::w_::make_outer_hgl(wiring_, size_hgl);
        return ::hgl::demo_hgl::structs_hgl::m_::w_::read_outer_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::outer_ticks_hgl
namespace w_
{
// outer_ticks(size: i64) -> i64 (graph), module demo.structs, line 112
::hgraph::Port<::hgraph::TS<::hgraph::Int>> outer_ticks_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> size_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::outer_ticks_hgl::impl_::compose(wiring_, size_hgl, call_site_);
}
}  // namespace w_

namespace n_::outer_deltas_hgl
{
// outer_deltas(size: i64) -> Outer (node), module demo.structs, line 118
struct impl_
{
    static constexpr auto name = "demo.structs::outer_deltas";

    static void eval([[maybe_unused]] ::hgraph::In<"size", ::hgraph::TS<::hgraph::Int>> size_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> out_)
    {
        // when, line 119 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(size_hgl), 1, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::Outer_hgl{::hgl::demo_hgl::structs_hgl::m_::Inner_hgl{1, 2}, ::hglrt::checked_whole(size_hgl)});
                return;
            }
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::d_::Outer_hgl{::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl{::std::nullopt, ::hglrt::checked_whole(size_hgl), {}}, ::std::nullopt, {}});
            return;
        }
    }
};
}  // namespace n_::outer_deltas_hgl
namespace w_
{
// outer_deltas(size: i64) -> Outer (node), module demo.structs, line 118
::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> outer_deltas_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> size_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::outer_deltas_hgl::impl_>(wiring_, size_hgl);
}
}  // namespace w_

namespace n_::bid_delta_hgl
{
// bid_delta(quote: NotedQuote) -> i64? (node), module demo.structs, line 132
struct impl_
{
    static constexpr auto name = "demo.structs::bid_delta";

    static void eval([[maybe_unused]] ::hgraph::In<"quote", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>> quote_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> out_)
    {
        if (!((::hglrt::fn_is_active(quote_hgl) && ::hglrt::ticked(quote_hgl)))) return;
        // when, line 133 (TIME-3)
        {
            ::hglrt::publish(out_, (::hglrt::fn_delta_value(quote_hgl)).bid_hgl);
            return;
        }
    }
};
}  // namespace n_::bid_delta_hgl
namespace w_
{
// bid_delta(quote: NotedQuote) -> i64? (node), module demo.structs, line 132
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> bid_delta_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>> quote_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::bid_delta_hgl::impl_>(wiring_, quote_hgl);
}
}  // namespace w_

namespace n_::nullable_delta_payload_hgl
{
// nullable_delta_payload(input: i64?) -> i64? (node), module demo.structs, line 146
struct impl_
{
    static constexpr auto name = "demo.structs::nullable_delta_payload";

    static void eval([[maybe_unused]] ::hgraph::In<"input", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> input_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> out_)
    {
        // when, line 147 (TIME-3)
        if (::hglrt::fn_modified(input_hgl))
        {
            ::hglrt::publish(out_, (::hglrt::fn_delta_value(input_hgl)).value);
            return;
        }
    }
};
}  // namespace n_::nullable_delta_payload_hgl
namespace w_
{
// nullable_delta_payload(input: i64?) -> i64? (node), module demo.structs, line 146
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> nullable_delta_payload_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> input_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::nullable_delta_payload_hgl::impl_>(wiring_, input_hgl);
}
}  // namespace w_

namespace n_::doubled_hgl
{
// doubled(reading: i64?) -> i64 (node), module demo.structs, line 157
struct impl_
{
    static constexpr auto name = "demo.structs::doubled";

    static void eval([[maybe_unused]] ::hgraph::In<"reading", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> reading_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 158 (TIME-3)
        {
            if ((!::hglrt::checked_whole(reading_hgl).has_value()))
            {
                ::hglrt::publish(out_, 0);
                return;
            }
            ::hglrt::publish(out_, ::hglrt::mul__i64_i64(::hglrt::nullable_payload(reading_hgl), 2));
            return;
        }
    }
};
}  // namespace n_::doubled_hgl
namespace w_
{
// doubled(reading: i64?) -> i64 (node), module demo.structs, line 157
::hgraph::Port<::hgraph::TS<::hgraph::Int>> doubled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> reading_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::doubled_hgl::impl_>(wiring_, reading_hgl);
}
}  // namespace w_

namespace n_::action_hgl
{
// action(code: i64) -> i64? (node), module demo.structs, line 168
struct impl_
{
    static constexpr auto name = "demo.structs::action";

    static void eval([[maybe_unused]] ::hgraph::In<"code", ::hgraph::TS<::hgraph::Int>> code_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> out_)
    {
        // TIME-7, END-4: a write that would make `out` valid again fails.
        ::hglrt::Invalidation invalidated_;
        // when, line 170 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(code_hgl), 2, 0.0, 0.0))
            {
                (invalidated_.mark(), ::hglrt::fn_invalidate(out_));
            }
            else if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(code_hgl), 1, 0.0, 0.0))
            {
                ::hglrt::publish(out_, invalidated_.admit(out_, ::std::nullopt));
                return;
            }
            else
            {
                ::hglrt::publish(out_, invalidated_.admit(out_, 7));
                return;
            }
        }
    }
};
}  // namespace n_::action_hgl
namespace w_
{
// action(code: i64) -> i64? (node), module demo.structs, line 168
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> action_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> code_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::action_hgl::impl_>(wiring_, code_hgl);
}
}  // namespace w_

namespace n_::sample_timestamp_hgl
{
// sample_timestamp(sample: bool, watched: i64?) -> datetime? (node), module demo.structs, line 177
struct impl_
{
    static constexpr auto name = "demo.structs::sample_timestamp";

    static void eval([[maybe_unused]] ::hgraph::In<"sample", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> sample_hgl, [[maybe_unused]] ::hgraph::In<"watched", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> watched_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Optional<::hgraph::DateTime>>> out_)
    {
        // when, line 178 (TIME-3)
        if (::hglrt::fn_modified(sample_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::fn_last_modified(watched_hgl));
            return;
        }
    }
};
}  // namespace n_::sample_timestamp_hgl
namespace w_
{
// sample_timestamp(sample: bool, watched: i64?) -> datetime? (node), module demo.structs, line 177
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::DateTime>>> sample_timestamp_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sample_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> watched_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::sample_timestamp_hgl::impl_>(wiring_, sample_hgl, watched_hgl);
}
}  // namespace w_

namespace n_::scalar_timestamp_hgl
{
// scalar_timestamp(code: i64, sample: bool) -> datetime? (graph), module demo.structs, line 181
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::DateTime>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> code_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sample_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::scalar_timestamp", call_site_};
        return body_(wiring_, code_hgl, sample_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::DateTime>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> code_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sample_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::structs_hgl::m_::w_::action_hgl(wiring_, code_hgl);
        return ::hgl::demo_hgl::structs_hgl::m_::w_::sample_timestamp_hgl(wiring_, sample_hgl, port_00_);
    }
};
}  // namespace n_::scalar_timestamp_hgl
namespace w_
{
// scalar_timestamp(code: i64, sample: bool) -> datetime? (graph), module demo.structs, line 181
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::DateTime>>> scalar_timestamp_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> code_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> sample_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::scalar_timestamp_hgl::impl_::compose(wiring_, code_hgl, sample_hgl, call_site_);
}
}  // namespace w_

namespace n_::whole_plain_hgl
{
// whole_plain(bid: i64) -> atomic<PlainQuote> (node), module demo.structs, line 199
struct impl_
{
    static constexpr auto name = "demo.structs::whole_plain";

    static void eval([[maybe_unused]] ::hgraph::In<"bid", ::hgraph::TS<::hgraph::Int>> bid_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>> out_)
    {
        // when, line 200 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl{::hglrt::checked_whole(bid_hgl), ::hglrt::add__i64_i64(::hglrt::checked_whole(bid_hgl), 1)});
            return;
        }
    }
};
}  // namespace n_::whole_plain_hgl
namespace w_
{
// whole_plain(bid: i64) -> atomic<PlainQuote> (node), module demo.structs, line 199
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>> whole_plain_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::whole_plain_hgl::impl_>(wiring_, bid_hgl);
}
}  // namespace w_

namespace n_::spread_hgl
{
// spread(quote: atomic<PlainQuote>) -> i64 (node), module demo.structs, line 203
struct impl_
{
    static constexpr auto name = "demo.structs::spread";

    static void eval([[maybe_unused]] ::hgraph::In<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 204 (TIME-3)
        {
            ::hglrt::publish(out_, [&] { const ::hgraph::Int argument_00_ = ::hglrt::sub__i64_i64((::hglrt::checked_whole(quote_hgl)).ask_hgl, (::hglrt::checked_whole(quote_hgl)).bid_hgl); const ::hgraph::Int argument_01_ = (::hglrt::fn_delta_value(quote_hgl)).bid_hgl; return ::hglrt::add__i64_i64(argument_00_, argument_01_); }());
            return;
        }
    }
};
}  // namespace n_::spread_hgl
namespace w_
{
// spread(quote: atomic<PlainQuote>) -> i64 (node), module demo.structs, line 203
::hgraph::Port<::hgraph::TS<::hgraph::Int>> spread_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::PlainQuote_hgl>> quote_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::spread_hgl::impl_>(wiring_, quote_hgl);
}
}  // namespace w_

namespace n_::spread_of_hgl
{
// spread_of(bid: i64) -> i64 (graph), module demo.structs, line 207
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::spread_of", call_site_};
        return body_(wiring_, bid_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::structs_hgl::m_::w_::whole_plain_hgl(wiring_, bid_hgl);
        return ::hgl::demo_hgl::structs_hgl::m_::w_::spread_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::spread_of_hgl
namespace w_
{
// spread_of(bid: i64) -> i64 (graph), module demo.structs, line 207
::hgraph::Port<::hgraph::TS<::hgraph::Int>> spread_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::spread_of_hgl::impl_::compose(wiring_, bid_hgl, call_site_);
}
}  // namespace w_

namespace n_::pair_sum_hgl
{
// pair_sum(pair: tuple<i64, i64>) -> i64 (node), module demo.structs, line 213
struct impl_
{
    static constexpr auto name = "demo.structs::pair_sum";

    static void eval([[maybe_unused]] ::hgraph::In<"pair", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        if (!((::hglrt::fn_is_active(pair_hgl) && ::hglrt::ticked(pair_hgl)))) return;
        // when, line 214 (TIME-3)
        if (::hglrt::fn_all_valid(pair_hgl))
        {
            ::hglrt::publish(out_, [&] { const ::hgraph::Int argument_00_ = ::hglrt::checked_whole(::hglrt::child<0>(pair_hgl)); const ::hgraph::Int argument_01_ = ::hglrt::checked_whole(::hglrt::child<1>(pair_hgl)); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }());
            return;
        }
    }
};
}  // namespace n_::pair_sum_hgl
namespace w_
{
// pair_sum(pair: tuple<i64, i64>) -> i64 (node), module demo.structs, line 213
::hgraph::Port<::hgraph::TS<::hgraph::Int>> pair_sum_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::pair_sum_hgl::impl_>(wiring_, pair_hgl);
}
}  // namespace w_

namespace n_::first_of_hgl
{
// first_of(pair: tuple<i64, str>) -> i64 (graph), module demo.structs, line 217
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> pair_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::first_of", call_site_};
        return body_(wiring_, pair_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> pair_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::field_port<0>(pair_hgl);
    }
};
}  // namespace n_::first_of_hgl
namespace w_
{
// first_of(pair: tuple<i64, str>) -> i64 (graph), module demo.structs, line 217
::hgraph::Port<::hgraph::TS<::hgraph::Int>> first_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> pair_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::first_of_hgl::impl_::compose(wiring_, pair_hgl, call_site_);
}
}  // namespace w_

namespace n_::wrap_hgl
{
// wrap(bid: i64) -> Wrapped (node), module demo.structs, line 230
struct impl_
{
    static constexpr auto name = "demo.structs::wrap";

    static void eval([[maybe_unused]] ::hgraph::In<"bid", ::hgraph::TS<::hgraph::Int>> bid_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl, ::hgraph::Field<"noted", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> out_)
    {
        // when, line 231 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::d_::Wrapped_hgl{::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl{::hglrt::checked_whole(bid_hgl), ::std::nullopt, {}}, ::hglrt::checked_whole(bid_hgl), {}});
            return;
        }
    }
};
}  // namespace n_::wrap_hgl
namespace w_
{
// wrap(bid: i64) -> Wrapped (node), module demo.structs, line 230
::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl, ::hgraph::Field<"noted", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> wrap_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::wrap_hgl::impl_>(wiring_, bid_hgl);
}
}  // namespace w_

namespace n_::wrapped_sum_hgl
{
// wrapped_sum(wrapped: Wrapped) -> i64 (node), module demo.structs, line 234
struct impl_
{
    static constexpr auto name = "demo.structs::wrapped_sum";

    static void eval([[maybe_unused]] ::hgraph::In<"wrapped", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl, ::hgraph::Field<"noted", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> wrapped_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        if (!((::hglrt::fn_is_active(wrapped_hgl) && ::hglrt::ticked(wrapped_hgl)))) return;
        // when, line 235 (TIME-3)
        if (::hglrt::fn_all_valid(wrapped_hgl) && ::hglrt::fn_all_valid(::hglrt::child<0>(wrapped_hgl)))
        {
            [[maybe_unused]] const ::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl whole_hgl = ::hglrt::checked_whole(wrapped_hgl);
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(((whole_hgl).noted_hgl).bid_hgl, (whole_hgl).count_hgl));
            return;
        }
    }
};
}  // namespace n_::wrapped_sum_hgl
namespace w_
{
// wrapped_sum(wrapped: Wrapped) -> i64 (node), module demo.structs, line 234
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wrapped_sum_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl, ::hgraph::Field<"noted", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> wrapped_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::wrapped_sum_hgl::impl_>(wiring_, wrapped_hgl);
}
}  // namespace w_

namespace n_::wrapped_of_hgl
{
// wrapped_of(bid: i64) -> i64 (graph), module demo.structs, line 241
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::wrapped_of", call_site_};
        return body_(wiring_, bid_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::structs_hgl::m_::w_::wrap_hgl(wiring_, bid_hgl);
        return ::hgl::demo_hgl::structs_hgl::m_::w_::wrapped_sum_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::wrapped_of_hgl
namespace w_
{
// wrapped_of(bid: i64) -> i64 (graph), module demo.structs, line 241
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wrapped_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::wrapped_of_hgl::impl_::compose(wiring_, bid_hgl, call_site_);
}
}  // namespace w_

namespace n_::atomic_bid_hgl
{
// atomic_bid(quote: atomic<MarketQuote>) -> i64 (node), module demo.structs, line 257
struct impl_
{
    static constexpr auto name = "demo.structs::atomic_bid";

    static void eval([[maybe_unused]] ::hgraph::In<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 258 (TIME-3)
        {
            ::hglrt::publish(out_, (::hglrt::checked_whole(quote_hgl)).bid_hgl);
            return;
        }
    }
};
}  // namespace n_::atomic_bid_hgl
namespace w_
{
// atomic_bid(quote: atomic<MarketQuote>) -> i64 (node), module demo.structs, line 257
::hgraph::Port<::hgraph::TS<::hgraph::Int>> atomic_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::atomic_bid_hgl::impl_>(wiring_, quote_hgl);
}
}  // namespace w_

// quote_amount(quote: MarketQuote) -> i64 (`const fn`), module demo.structs, line 273
::hgraph::Int quote_amount_hgl([[maybe_unused]] ::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl quote_hgl)
{
    return (quote_hgl).bid_hgl;
}

namespace n_::observed_bid_hgl
{
// observed_bid(quote: atomic<MarketQuote>) -> i64 (graph), module demo.structs, line 275
struct impl_
{
    // The call of `quote_amount` on line 275, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.structs:quote_amount";
        static void eval([[maybe_unused]] ::hgraph::In<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::quote_amount_hgl(::hglrt::checked_whole(quote_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::observed_bid", call_site_};
        return body_(wiring_, quote_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<lifted_00_>(wiring_, quote_hgl);
    }
};
}  // namespace n_::observed_bid_hgl
namespace w_
{
// observed_bid(quote: atomic<MarketQuote>) -> i64 (graph), module demo.structs, line 275
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observed_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::observed_bid_hgl::impl_::compose(wiring_, quote_hgl, call_site_);
}
}  // namespace w_

namespace n_::whole_noted_hgl
{
// whole_noted(bid: i64) -> atomic<NotedQuote> (node), module demo.structs, line 287
struct impl_
{
    static constexpr auto name = "demo.structs::whole_noted";

    static void eval([[maybe_unused]] ::hgraph::In<"bid", ::hgraph::TS<::hgraph::Int>> bid_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> out_)
    {
        // when, line 288 (TIME-3)
        {
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d117_::of_i64_hgl(::hglrt::checked_whole(bid_hgl), 1))
            {
                ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{::hglrt::checked_whole(bid_hgl), ::hgraph::Str{"high"}});
                return;
            }
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{::hglrt::checked_whole(bid_hgl), ::std::nullopt});
            return;
        }
    }
};
}  // namespace n_::whole_noted_hgl
namespace w_
{
// whole_noted(bid: i64) -> atomic<NotedQuote> (node), module demo.structs, line 287
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> whole_noted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::whole_noted_hgl::impl_>(wiring_, bid_hgl);
}
}  // namespace w_

namespace n_::note_or_none_hgl
{
// note_or_none(quote: atomic<NotedQuote>) -> str (node), module demo.structs, line 294
struct impl_
{
    static constexpr auto name = "demo.structs::note_or_none";

    static void eval([[maybe_unused]] ::hgraph::In<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 295 (TIME-3)
        {
            [[maybe_unused]] const ::std::optional<::hgraph::Str> note_hgl = (::hglrt::checked_whole(quote_hgl)).note_hgl;
            if ((!note_hgl.has_value()))
            {
                ::hglrt::publish(out_, ::hgraph::Str{"none"});
                return;
            }
            ::hglrt::publish(out_, (*note_hgl));
            return;
        }
    }
};
}  // namespace n_::note_or_none_hgl
namespace w_
{
// note_or_none(quote: atomic<NotedQuote>) -> str (node), module demo.structs, line 294
::hgraph::Port<::hgraph::TS<::hgraph::Str>> note_or_none_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> quote_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::note_or_none_hgl::impl_>(wiring_, quote_hgl);
}
}  // namespace w_

namespace n_::noted_note_hgl
{
// noted_note(bid: i64) -> str? (graph), module demo.structs, line 302
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::noted_note", call_site_};
        return body_(wiring_, bid_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::structs_hgl::m_::w_::whole_noted_hgl(wiring_, bid_hgl);
        return ::hglrt::atomic_field<1, ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>(wiring_, port_00_);
    }
};
}  // namespace n_::noted_note_hgl
namespace w_
{
// noted_note(bid: i64) -> str? (graph), module demo.structs, line 302
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> noted_note_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::noted_note_hgl::impl_::compose(wiring_, bid_hgl, call_site_);
}
}  // namespace w_

namespace n_::whole_wrapped_hgl
{
// whole_wrapped(bid: i64) -> atomic<Wrapped> (node), module demo.structs, line 304
struct impl_
{
    static constexpr auto name = "demo.structs::whole_wrapped";

    static void eval([[maybe_unused]] ::hgraph::In<"bid", ::hgraph::TS<::hgraph::Int>> bid_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> out_)
    {
        // when, line 305 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl{::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{::hglrt::checked_whole(bid_hgl), ::std::nullopt}, ::hglrt::checked_whole(bid_hgl)});
            return;
        }
    }
};
}  // namespace n_::whole_wrapped_hgl
namespace w_
{
// whole_wrapped(bid: i64) -> atomic<Wrapped> (node), module demo.structs, line 304
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> whole_wrapped_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::whole_wrapped_hgl::impl_>(wiring_, bid_hgl);
}
}  // namespace w_

namespace n_::wrapped_note_hgl
{
// wrapped_note(wrapped: atomic<Wrapped>) -> bool (node), module demo.structs, line 308
struct impl_
{
    static constexpr auto name = "demo.structs::wrapped_note";

    static void eval([[maybe_unused]] ::hgraph::In<"wrapped", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> wrapped_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 309 (TIME-3)
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::structs_hgl::m_::note_is_null_hgl((::hglrt::checked_whole(wrapped_hgl)).noted_hgl));
            return;
        }
    }
};
}  // namespace n_::wrapped_note_hgl
namespace w_
{
// wrapped_note(wrapped: atomic<Wrapped>) -> bool (node), module demo.structs, line 308
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> wrapped_note_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> wrapped_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::wrapped_note_hgl::impl_>(wiring_, wrapped_hgl);
}
}  // namespace w_

namespace n_::held_count_hgl
{
// held_count(holding: Holding) -> i64 (node), module demo.structs, line 319
struct impl_
{
    static constexpr auto name = "demo.structs::held_count";

    static void eval([[maybe_unused]] ::hgraph::In<"holding", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl, ::hgraph::Field<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> holding_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        if (!((::hglrt::fn_is_active(holding_hgl) && ::hglrt::ticked(holding_hgl)))) return;
        // when, line 320 (TIME-3)
        if (::hglrt::fn_all_valid(holding_hgl))
        {
            [[maybe_unused]] const ::hgl::demo_hgl::structs_hgl::m_::Holding_hgl whole_hgl = ::hglrt::checked_whole(holding_hgl);
            ::hglrt::publish(out_, (whole_hgl).count_hgl);
            return;
        }
    }
};
}  // namespace n_::held_count_hgl
namespace w_
{
// held_count(holding: Holding) -> i64 (node), module demo.structs, line 319
::hgraph::Port<::hgraph::TS<::hgraph::Int>> held_count_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl, ::hgraph::Field<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> holding_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::held_count_hgl::impl_>(wiring_, holding_hgl);
}
}  // namespace w_

namespace n_::quoted_total_hgl
{
// quoted_total(pair: tuple<MarketQuote, i64>) -> i64 (node), module demo.structs, line 344
struct impl_
{
    static constexpr auto name = "demo.structs::quoted_total";

    static void eval([[maybe_unused]] ::hgraph::In<"pair", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        if (!((::hglrt::fn_is_active(pair_hgl) && ::hglrt::ticked(pair_hgl)))) return;
        // when, line 345 (TIME-3)
        if (::hglrt::fn_all_valid(pair_hgl) && ::hglrt::fn_all_valid(::hglrt::child<0>(pair_hgl)))
        {
            ::hglrt::publish(out_, [&] { const ::hgraph::Int argument_00_ = ::hglrt::checked_whole(::hglrt::child<0>(::hglrt::child<0>(pair_hgl))); const ::hgraph::Int argument_01_ = ::hglrt::checked_whole(::hglrt::child<1>(pair_hgl)); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }());
            return;
        }
    }
};
}  // namespace n_::quoted_total_hgl
namespace w_
{
// quoted_total(pair: tuple<MarketQuote, i64>) -> i64 (node), module demo.structs, line 344
::hgraph::Port<::hgraph::TS<::hgraph::Int>> quoted_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::quoted_total_hgl::impl_>(wiring_, pair_hgl);
}
}  // namespace w_

namespace n_::nested_total_hgl
{
// nested_total(pair: tuple<tuple<i64, i64>, i64>) -> i64 (node), module demo.structs, line 348
struct impl_
{
    static constexpr auto name = "demo.structs::nested_total";

    static void eval([[maybe_unused]] ::hgraph::In<"pair", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        if (!((::hglrt::fn_is_active(pair_hgl) && ::hglrt::ticked(pair_hgl)))) return;
        // when, line 349 (TIME-3)
        if (::hglrt::fn_all_valid(pair_hgl) && ::hglrt::fn_all_valid(::hglrt::child<0>(pair_hgl)))
        {
            ::hglrt::publish(out_, [&] { const ::hgraph::Int argument_02_ = [&] { const ::hgraph::Int argument_00_ = ::hglrt::checked_whole(::hglrt::child<0>(::hglrt::child<0>(pair_hgl))); const ::hgraph::Int argument_01_ = ::hglrt::checked_whole(::hglrt::child<1>(::hglrt::child<0>(pair_hgl))); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }(); const ::hgraph::Int argument_03_ = ::hglrt::checked_whole(::hglrt::child<1>(pair_hgl)); return ::hglrt::add__i64_i64(argument_02_, argument_03_); }());
            return;
        }
    }
};
}  // namespace n_::nested_total_hgl
namespace w_
{
// nested_total(pair: tuple<tuple<i64, i64>, i64>) -> i64 (node), module demo.structs, line 348
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::structs_hgl::m_::n_::nested_total_hgl::impl_>(wiring_, pair_hgl);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::structs_hgl::m_

namespace hgl::demo_hgl::structs_hgl::m_::t_
{

void a_tuple_is_valid_once_one_position_is_and_all_valid_once_both_are_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_012_ = ::hglrt::testing::evaluate<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, false};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 3, ::std::nullopt, 8};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::structs_hgl::m_::w_::observe_part_validity_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        struct held_010_
        {
            static void eval(::hgraph::In<"result", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::tuple<::hgraph::Bool, ::hgraph::Bool>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>(now_, ::std::move(whole_));
            }
        };
        const auto result_011_ = port_09_;
        ::hgraph::wire<held_010_>(wiring_, result_011_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1tuple_1bool_1_1bool_1_1hgl(wiring_, result_011_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_013_ = ::hglrt::testing::Dense<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>{::hglrt::testing::Cell<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>{::std::tuple<::hgraph::Bool, ::hgraph::Bool>{false, false}}}, ::hglrt::testing::Cell<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>{::std::tuple<::hgraph::Bool, ::hgraph::Bool>{true, false}}}, ::hglrt::testing::Cell<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>{::std::tuple<::hgraph::Bool, ::hgraph::Bool>{true, false}}}, ::hglrt::testing::Cell<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Bool, ::hgraph::Bool>>{::std::tuple<::hgraph::Bool, ::hgraph::Bool>{true, true}}}};
        ::hglrt::testing::expect_same(left_012_, right_013_);
    }();
}

void a_struct_with_an_optional_field_is_all_valid_and_read_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::std::tuple<::hgraph::Bool, ::hgraph::Bool, ::hgraph::Bool>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 5};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::structs_hgl::m_::w_::observe_noted_quote_hgl(wiring_, argument_04_, argument_05_);
        struct held_07_
        {
            static void eval(::hgraph::In<"result", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>, ::hgraph::Field<"2", ::hgraph::TS<::hgraph::Bool>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::tuple<::hgraph::Bool, ::hgraph::Bool, ::hgraph::Bool>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::tuple<::hgraph::Bool, ::hgraph::Bool, ::hgraph::Bool>>(now_, ::std::move(whole_));
            }
        };
        const auto result_08_ = port_06_;
        ::hgraph::wire<held_07_>(wiring_, result_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1tuple_1bool_1_1bool_1_1bool_1_1hgl(wiring_, result_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::std::tuple<::hgraph::Bool, ::hgraph::Bool, ::hgraph::Bool>>{::std::nullopt, ::hglrt::testing::Cell<::std::tuple<::hgraph::Bool, ::hgraph::Bool, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Bool, ::hgraph::Bool, ::hgraph::Bool>>{::std::tuple<::hgraph::Bool, ::hgraph::Bool, ::hgraph::Bool>{true, true, false}}}};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
}

void a_whole_tuple_is_a_trace_cell_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::std::tuple<::hgraph::Int, ::hgraph::Str>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1tuple_1i64_1_1str_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}, ::std::nullopt, ::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::relay_pair_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Str>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::tuple<::hgraph::Int, ::hgraph::Str>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1tuple_1i64_1_1str_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}, ::std::nullopt, ::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_nested_struct_field_is_written_and_read_by_its_parts_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 3, ::std::nullopt, 4}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::outer_ticks_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 33, ::std::nullopt, 44};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_nested_struct_delta_is_recorded_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 5}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::outer_deltas_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1demo_1structs_1_1Outer_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>{::hgl::demo_hgl::structs_hgl::m_::d_::Outer_hgl{::hgl::demo_hgl::structs_hgl::m_::d_::Inner_hgl{1, 2, {}}, 1, {}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::Outer_hgl>{::hgl::demo_hgl::structs_hgl::m_::Outer_hgl{::hgl::demo_hgl::structs_hgl::m_::Inner_hgl{1, 5}, 1}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_struct_delta_reads_the_field_that_changed_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1demo_1structs_1_1NotedQuote_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{1, ::hgraph::Str{"a"}}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl{::std::nullopt, ::hgraph::Str{"b"}, {}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::d_::NotedQuote_hgl{3, ::std::nullopt, {}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::bid_delta_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::optional<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::optional<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1i64_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{1}, ::std::optional<::hgraph::Int>{::std::nullopt}, ::std::optional<::hgraph::Int>{3}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_published_null_has_a_delta_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{7}, ::std::optional<::hgraph::Int>{::std::nullopt}, ::std::nullopt, ::std::optional<::hgraph::Int>{::std::nullopt}, ::std::optional<::hgraph::Int>{0}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::nullable_delta_payload_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::optional<::hgraph::Int>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::optional<::hgraph::Int>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1i64_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{7}, ::std::optional<::hgraph::Int>{::std::nullopt}, ::std::nullopt, ::std::optional<::hgraph::Int>{::std::nullopt}, ::std::optional<::hgraph::Int>{0}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_narrowed_read_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{::std::nullopt}, ::std::optional<::hgraph::Int>{2}, ::std::nullopt, ::std::optional<::hgraph::Int>{5}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::doubled_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 4, ::std::nullopt, 10};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void last_modified_follows_the_last_publication_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgraph::DateTime t_hgl = ::hgl::core_hgl::m_::earliest_start_hgl();
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::DateTime>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 0, ::std::nullopt, 0, 2, 1};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true, true, true, true};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::structs_hgl::m_::w_::scalar_timestamp_hgl(wiring_, argument_04_, argument_05_);
        struct held_07_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TS<::hgraph::Optional<::hgraph::DateTime>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::optional<::hgraph::DateTime>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::optional<::hgraph::DateTime>>(now_, ::std::move(whole_));
            }
        };
        const auto result_08_ = port_06_;
        ::hgraph::wire<held_07_>(wiring_, result_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1datetime_1_1hgl(wiring_, result_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::std::optional<::hgraph::DateTime>>{::std::optional<::hgraph::DateTime>{::std::nullopt}, ::std::optional<::hgraph::DateTime>{::hglrt::add__datetime_duration(t_hgl, ::hgraph::TimeDelta{1})}, ::std::optional<::hgraph::DateTime>{::hglrt::add__datetime_duration(t_hgl, ::hgraph::TimeDelta{1})}, ::std::optional<::hgraph::DateTime>{::hglrt::add__datetime_duration(t_hgl, ::hgraph::TimeDelta{3})}, ::std::optional<::hgraph::DateTime>{::std::nullopt}, ::std::optional<::hgraph::DateTime>{::hglrt::add__datetime_duration(t_hgl, ::hgraph::TimeDelta{5})}};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
}

void an_atomic_input_is_read_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 5}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::spread_of_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 6};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_tuple_position_is_read_and_projected_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1tuple_1i64_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::tuple<::hgraph::Int, ::hgraph::Int>>{::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Int>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Int>>{::std::tuple<::hgraph::Int, ::hgraph::Int>{1, 2}}}, ::std::nullopt, ::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Int>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Int>>{::std::tuple<::hgraph::Int, ::hgraph::Int>{3, 4}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::pair_sum_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{3, ::std::nullopt, 7};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1tuple_1i64_1_1str_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}, ::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}, start_));
        const auto port_05_ = ::hgl::demo_hgl::structs_hgl::m_::w_::first_of_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void a_struct_that_holds_one_with_an_optional_field_is_read_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::wrapped_of_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 4};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void an_atomic_struct_is_a_trace_cell_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, 11};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{12, 13, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::structs_hgl::m_::w_::whole_quote_hgl(wiring_, argument_04_, argument_05_);
        struct held_07_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>(now_, ::std::move(whole_));
            }
        };
        const auto result_08_ = port_06_;
        ::hgraph::wire<held_07_>(wiring_, result_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1atomic_1demo_1structs_1_1MarketQuote_1_1hgl(wiring_, result_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{10, 12}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{10, 13}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{11, 13}}}};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
}

void an_atomic_struct_is_replayed_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1atomic_1demo_1structs_1_1MarketQuote_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>{::hglrt::testing::Cell<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{1, 2}}, ::std::nullopt, ::hglrt::testing::Cell<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{3, 4}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::atomic_bid_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, 3};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void an_atomic_struct_is_given_whole_to_a_lifted_helper_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1atomic_1demo_1structs_1_1MarketQuote_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>{::hglrt::testing::Cell<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{1, 2}}, ::hglrt::testing::Cell<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{3, 4}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::observed_bid_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 3};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void an_atomic_struct_with_an_optional_field_is_one_endpoint_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl, ::hgraph::Field<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1demo_1structs_1_1Holding_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl>{::std::nullopt}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::held_count_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = ::hglrt::testing::evaluate<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_05_ = ::hgl::demo_hgl::structs_hgl::m_::w_::whole_noted_hgl(wiring_, input_04_);
        struct held_06_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>(now_, ::std::move(whole_));
            }
        };
        const auto result_07_ = port_05_;
        ::hgraph::wire<held_06_>(wiring_, result_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1atomic_1demo_1structs_1_1NotedQuote_1_1hgl(wiring_, result_07_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_09_ = ::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{1, ::std::nullopt}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{2, ::hgraph::Str{"high"}}}}};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_012_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1atomic_1demo_1structs_1_1NotedQuote_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>{::hglrt::testing::Cell<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>{::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{1, ::std::nullopt}}, ::std::nullopt, ::hglrt::testing::Cell<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>{::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{3, ::hgraph::Str{"n"}}}}, start_));
        const auto port_011_ = ::hgl::demo_hgl::structs_hgl::m_::w_::note_or_none_hgl(wiring_, input_010_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_011_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_013_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"none"}, ::std::nullopt, ::hgraph::Str{"n"}};
        ::hglrt::testing::expect_same(left_012_, right_013_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::Str>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_014_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_015_ = ::hgl::demo_hgl::structs_hgl::m_::w_::noted_note_hgl(wiring_, input_014_);
        struct held_016_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::optional<::hgraph::Str>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::optional<::hgraph::Str>>(now_, ::std::move(whole_));
            }
        };
        const auto result_017_ = port_015_;
        ::hgraph::wire<held_016_>(wiring_, result_017_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1str_1_1hgl(wiring_, result_017_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_019_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Str>>{::std::optional<::hgraph::Str>{::std::nullopt}, ::std::optional<::hgraph::Str>{::hgraph::Str{"high"}}};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_024_ = ::hglrt::testing::evaluate<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_020_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_021_ = ::hgl::demo_hgl::structs_hgl::m_::w_::whole_wrapped_hgl(wiring_, input_020_);
        struct held_022_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>>(now_, ::std::move(whole_));
            }
        };
        const auto result_023_ = port_021_;
        ::hgraph::wire<held_022_>(wiring_, result_023_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1atomic_1demo_1structs_1_1Wrapped_1_1hgl(wiring_, result_023_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_025_ = ::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>{::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl{::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{1, ::std::nullopt}, 1}}}};
        ::hglrt::testing::expect_same(left_024_, right_025_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_028_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> input_026_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1atomic_1demo_1structs_1_1Wrapped_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>>{::hglrt::testing::Cell<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>>{::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl{::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{1, ::hgraph::Str{"n"}}, 1}}}, start_));
        const auto port_027_ = ::hgl::demo_hgl::structs_hgl::m_::w_::wrapped_note_hgl(wiring_, input_026_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_027_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_029_ = ::hglrt::testing::Dense<::hgraph::Bool>{false};
        ::hglrt::testing::expect_same(left_028_, right_029_);
    }();
}

void an_atomic_eval_kept_in_a_let_is_compared_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const auto seen_hgl = ::hglrt::testing::evaluate<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 11};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{12, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::structs_hgl::m_::w_::whole_quote_hgl(wiring_, argument_04_, argument_05_);
        struct held_07_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::atomic_trace<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>(now_, ::std::move(whole_));
            }
        };
        const auto result_08_ = port_06_;
        ::hgraph::wire<held_07_>(wiring_, result_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1atomic_1demo_1structs_1_1MarketQuote_1_1hgl(wiring_, result_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = seen_hgl;
        const auto right_010_ = ::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{10, 12}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{11, 12}}}};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
}

void a_whole_tuple_of_composites_is_a_trace_cell_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1tuple_1demo_1structs_1_1MarketQuote_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::tuple<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl, ::hgraph::Int>>{::hglrt::testing::Cell<::std::tuple<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl, ::hgraph::Int>>{::hglrt::testing::Whole<::std::tuple<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl, ::hgraph::Int>>{::std::tuple<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl, ::hgraph::Int>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{1, 2}, 3}}}, ::std::nullopt, ::hglrt::testing::Cell<::std::tuple<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl, ::hgraph::Int>>{::hglrt::testing::Whole<::std::tuple<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl, ::hgraph::Int>>{::std::tuple<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl, ::hgraph::Int>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{4, 5}, 6}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::quoted_total_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{4, ::std::nullopt, 10};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1tuple_1tuple_1i64_1_1i64_1_1_1i64_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::tuple<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int>>{::hglrt::testing::Cell<::std::tuple<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int>>{::hglrt::testing::Whole<::std::tuple<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int>>{::std::tuple<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int>{::std::tuple<::hgraph::Int, ::hgraph::Int>{1, 2}, 3}}}, ::hglrt::testing::Cell<::std::tuple<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int>>{::hglrt::testing::Whole<::std::tuple<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int>>{::std::tuple<::std::tuple<::hgraph::Int, ::hgraph::Int>, ::hgraph::Int>{::std::tuple<::hgraph::Int, ::hgraph::Int>{4, 5}, 6}}}}, start_));
        const auto port_05_ = ::hgl::demo_hgl::structs_hgl::m_::w_::nested_total_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{6, 15};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

}  // namespace hgl::demo_hgl::structs_hgl::m_::t_
