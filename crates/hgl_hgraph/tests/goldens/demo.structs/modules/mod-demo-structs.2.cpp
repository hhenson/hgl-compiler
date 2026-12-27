// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-structs.h"
#include "mod-core.h"

namespace hgl::demo_hgl::structs_hgl::m_
{

namespace n_::wrapped_sum_hgl
{
// wrapped_sum(wrapped: Wrapped) -> i64 (node), module demo.structs, line 339
struct impl_
{
    static constexpr auto name = "demo.structs::wrapped_sum";

    static void eval([[maybe_unused]] ::hgraph::In<"wrapped", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl, ::hgraph::Field<"noted", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> wrapped_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 340 (TIME-3)
        if (::hglrt::fn_all_valid(wrapped_hgl) && ::hglrt::fn_all_valid(::hglrt::child<0>(wrapped_hgl)))
        {
            [[maybe_unused]] const ::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl whole_hgl = ::hglrt::whole_value(wrapped_hgl);
            out_.set(::hglrt::add__i64_i64(((whole_hgl).noted_hgl).bid_hgl, (whole_hgl).count_hgl));
            return;
        }
    }
};
}  // namespace n_::wrapped_sum_hgl
namespace w_
{
// wrapped_sum(wrapped: Wrapped) -> i64 (node), module demo.structs, line 339
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wrapped_sum_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl, ::hgraph::Field<"noted", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl, ::hgraph::Field<"bid", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"note", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> wrapped_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::structs_hgl::m_::n_::wrapped_sum_hgl::impl_>(wiring_, wrapped_hgl);
}
}  // namespace w_

namespace n_::wrapped_of_hgl
{
// wrapped_of(bid: i64) -> i64 (graph), module demo.structs, line 346
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::wrapped_of"};
        return body_(wiring_, bid_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::structs_hgl::m_::w_::wrap_hgl(wiring_, bid_hgl);
        return ::hgl::demo_hgl::structs_hgl::m_::w_::wrapped_sum_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::wrapped_of_hgl
namespace w_
{
// wrapped_of(bid: i64) -> i64 (graph), module demo.structs, line 346
::hgraph::Port<::hgraph::TS<::hgraph::Int>> wrapped_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::wrapped_of_hgl::impl_::compose(wiring_, bid_hgl);
}
}  // namespace w_

namespace n_::atomic_bid_hgl
{
// atomic_bid(quote: atomic<MarketQuote>) -> i64 (node), module demo.structs, line 362
struct impl_
{
    static constexpr auto name = "demo.structs::atomic_bid";

    static void eval([[maybe_unused]] ::hgraph::In<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 363 (TIME-3)
        {
            out_.set((::hglrt::checked_value(quote_hgl)).bid_hgl);
            return;
        }
    }
};
}  // namespace n_::atomic_bid_hgl
namespace w_
{
// atomic_bid(quote: atomic<MarketQuote>) -> i64 (node), module demo.structs, line 362
::hgraph::Port<::hgraph::TS<::hgraph::Int>> atomic_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::structs_hgl::m_::n_::atomic_bid_hgl::impl_>(wiring_, quote_hgl);
}
}  // namespace w_

// quote_amount(quote: MarketQuote) -> i64 (`const fn`), module demo.structs, line 378
::hgraph::Int quote_amount_hgl([[maybe_unused]] ::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl quote_hgl)
{
    return (quote_hgl).bid_hgl;
}

namespace n_::observed_bid_hgl
{
// observed_bid(quote: atomic<MarketQuote>) -> i64 (graph), module demo.structs, line 380
struct impl_
{
    // The call of `quote_amount` on line 380, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto name = "demo.structs:quote_amount";
        static void eval([[maybe_unused]] ::hgraph::In<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            out_.set(::hgl::demo_hgl::structs_hgl::m_::quote_amount_hgl(::hglrt::checked_value(quote_hgl)));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::observed_bid"};
        return body_(wiring_, quote_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl)
    {
        ::hglrt::check_graph_body();
        return ::hgraph::wire<lifted_00_>(wiring_, quote_hgl);
    }
};
}  // namespace n_::observed_bid_hgl
namespace w_
{
// observed_bid(quote: atomic<MarketQuote>) -> i64 (graph), module demo.structs, line 380
::hgraph::Port<::hgraph::TS<::hgraph::Int>> observed_bid_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> quote_hgl)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::observed_bid_hgl::impl_::compose(wiring_, quote_hgl);
}
}  // namespace w_

namespace n_::whole_noted_hgl
{
// whole_noted(bid: i64) -> atomic<NotedQuote> (node), module demo.structs, line 392
struct impl_
{
    static constexpr auto name = "demo.structs::whole_noted";

    static void eval([[maybe_unused]] ::hgraph::In<"bid", ::hgraph::TS<::hgraph::Int>> bid_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> out_)
    {
        // when, line 393 (TIME-3)
        {
            if (::hgl::core_hgl::m_::c_::i_::gt_1_1T_1T_1hgl_d115_::of_i64_hgl(::hglrt::checked_value(bid_hgl), 1))
            {
                out_.set(::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{::hglrt::checked_value(bid_hgl), ::hgraph::Str{"high"}});
                return;
            }
            out_.set(::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{::hglrt::checked_value(bid_hgl), ::std::nullopt});
            return;
        }
    }
};
}  // namespace n_::whole_noted_hgl
namespace w_
{
// whole_noted(bid: i64) -> atomic<NotedQuote> (node), module demo.structs, line 392
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> whole_noted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::structs_hgl::m_::n_::whole_noted_hgl::impl_>(wiring_, bid_hgl);
}
}  // namespace w_

namespace n_::note_or_none_hgl
{
// note_or_none(quote: atomic<NotedQuote>) -> str (node), module demo.structs, line 399
struct impl_
{
    static constexpr auto name = "demo.structs::note_or_none";

    static void eval([[maybe_unused]] ::hgraph::In<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> quote_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 400 (TIME-3)
        {
            [[maybe_unused]] const ::std::optional<::hgraph::Str> note_hgl = (::hglrt::checked_value(quote_hgl)).note_hgl;
            if ((!note_hgl.has_value()))
            {
                out_.set(::hgraph::Str{"none"});
                return;
            }
            out_.set((*note_hgl));
            return;
        }
    }
};
}  // namespace n_::note_or_none_hgl
namespace w_
{
// note_or_none(quote: atomic<NotedQuote>) -> str (node), module demo.structs, line 399
::hgraph::Port<::hgraph::TS<::hgraph::Str>> note_or_none_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>> quote_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::structs_hgl::m_::n_::note_or_none_hgl::impl_>(wiring_, quote_hgl);
}
}  // namespace w_

namespace n_::noted_note_hgl
{
// noted_note(bid: i64) -> str? (graph), module demo.structs, line 407
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
    {
        const ::hglrt::ComposedGraph composed_{"demo.structs::noted_note"};
        return body_(wiring_, bid_hgl);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
    {
        ::hglrt::check_graph_body();
        const auto port_00_ = ::hgl::demo_hgl::structs_hgl::m_::w_::whole_noted_hgl(wiring_, bid_hgl);
        return ::hglrt::atomic_field<1, ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>(wiring_, port_00_);
    }
};
}  // namespace n_::noted_note_hgl
namespace w_
{
// noted_note(bid: i64) -> str? (graph), module demo.structs, line 407
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> noted_note_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
{
    return ::hgl::demo_hgl::structs_hgl::m_::n_::noted_note_hgl::impl_::compose(wiring_, bid_hgl);
}
}  // namespace w_

namespace n_::whole_wrapped_hgl
{
// whole_wrapped(bid: i64) -> atomic<Wrapped> (node), module demo.structs, line 409
struct impl_
{
    static constexpr auto name = "demo.structs::whole_wrapped";

    static void eval([[maybe_unused]] ::hgraph::In<"bid", ::hgraph::TS<::hgraph::Int>> bid_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> out_)
    {
        // when, line 410 (TIME-3)
        {
            out_.set(::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl{::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl{::hglrt::checked_value(bid_hgl), ::std::nullopt}, ::hglrt::checked_value(bid_hgl)});
            return;
        }
    }
};
}  // namespace n_::whole_wrapped_hgl
namespace w_
{
// whole_wrapped(bid: i64) -> atomic<Wrapped> (node), module demo.structs, line 409
::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> whole_wrapped_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> bid_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::structs_hgl::m_::n_::whole_wrapped_hgl::impl_>(wiring_, bid_hgl);
}
}  // namespace w_

namespace n_::wrapped_note_hgl
{
// wrapped_note(wrapped: atomic<Wrapped>) -> bool (node), module demo.structs, line 413
struct impl_
{
    static constexpr auto name = "demo.structs::wrapped_note";

    static void eval([[maybe_unused]] ::hgraph::In<"wrapped", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> wrapped_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        // when, line 414 (TIME-3)
        {
            out_.set(::hgl::demo_hgl::structs_hgl::m_::note_is_null_hgl((::hglrt::checked_value(wrapped_hgl)).noted_hgl));
            return;
        }
    }
};
}  // namespace n_::wrapped_note_hgl
namespace w_
{
// wrapped_note(wrapped: atomic<Wrapped>) -> bool (node), module demo.structs, line 413
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> wrapped_note_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::Wrapped_hgl>> wrapped_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::structs_hgl::m_::n_::wrapped_note_hgl::impl_>(wiring_, wrapped_hgl);
}
}  // namespace w_

namespace n_::held_count_hgl
{
// held_count(holding: Holding) -> i64 (node), module demo.structs, line 424
struct impl_
{
    static constexpr auto name = "demo.structs::held_count";

    static void eval([[maybe_unused]] ::hgraph::In<"holding", ::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl, ::hgraph::Field<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> holding_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 425 (TIME-3)
        if (::hglrt::fn_all_valid(holding_hgl))
        {
            [[maybe_unused]] const ::hgl::demo_hgl::structs_hgl::m_::Holding_hgl whole_hgl = ::hglrt::whole_value(holding_hgl);
            out_.set((whole_hgl).count_hgl);
            return;
        }
    }
};
}  // namespace n_::held_count_hgl
namespace w_
{
// held_count(holding: Holding) -> i64 (node), module demo.structs, line 424
::hgraph::Port<::hgraph::TS<::hgraph::Int>> held_count_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::structs_hgl::m_::Holding_hgl, ::hgraph::Field<"quote", ::hgraph::TS<::hgl::demo_hgl::structs_hgl::m_::NotedQuote_hgl>>, ::hgraph::Field<"count", ::hgraph::TS<::hgraph::Int>>>> holding_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::structs_hgl::m_::n_::held_count_hgl::impl_>(wiring_, holding_hgl);
}
}  // namespace w_

namespace n_::quoted_total_hgl
{
// quoted_total(pair: tuple<MarketQuote, i64>) -> i64 (node), module demo.structs, line 449
struct impl_
{
    static constexpr auto name = "demo.structs::quoted_total";

    static void eval([[maybe_unused]] ::hgraph::In<"pair", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 450 (TIME-3)
        if (::hglrt::fn_all_valid(pair_hgl) && ::hglrt::fn_all_valid(::hglrt::child<0>(pair_hgl)))
        {
            out_.set([&] { const ::hgraph::Int argument_00_ = ::hglrt::checked_value(::hglrt::child<0>(::hglrt::child<0>(pair_hgl))); const ::hgraph::Int argument_01_ = ::hglrt::checked_value(::hglrt::child<1>(pair_hgl)); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }());
            return;
        }
    }
};
}  // namespace n_::quoted_total_hgl
namespace w_
{
// quoted_total(pair: tuple<MarketQuote, i64>) -> i64 (node), module demo.structs, line 449
::hgraph::Port<::hgraph::TS<::hgraph::Int>> quoted_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::structs_hgl::m_::n_::quoted_total_hgl::impl_>(wiring_, pair_hgl);
}
}  // namespace w_

namespace n_::nested_total_hgl
{
// nested_total(pair: tuple<tuple<i64, i64>, i64>) -> i64 (node), module demo.structs, line 453
struct impl_
{
    static constexpr auto name = "demo.structs::nested_total";

    static void eval([[maybe_unused]] ::hgraph::In<"pair", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 454 (TIME-3)
        if (::hglrt::fn_all_valid(pair_hgl) && ::hglrt::fn_all_valid(::hglrt::child<0>(pair_hgl)))
        {
            out_.set([&] { const ::hgraph::Int argument_02_ = [&] { const ::hgraph::Int argument_00_ = ::hglrt::checked_value(::hglrt::child<0>(::hglrt::child<0>(pair_hgl))); const ::hgraph::Int argument_01_ = ::hglrt::checked_value(::hglrt::child<1>(::hglrt::child<0>(pair_hgl))); return ::hglrt::add__i64_i64(argument_00_, argument_01_); }(); const ::hgraph::Int argument_03_ = ::hglrt::checked_value(::hglrt::child<1>(pair_hgl)); return ::hglrt::add__i64_i64(argument_02_, argument_03_); }());
            return;
        }
    }
};
}  // namespace n_::nested_total_hgl
namespace w_
{
// nested_total(pair: tuple<tuple<i64, i64>, i64>) -> i64 (node), module demo.structs, line 453
::hgraph::Port<::hgraph::TS<::hgraph::Int>> nested_total_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> pair_hgl)
{
    return ::hgraph::wire<::hgl::demo_hgl::structs_hgl::m_::n_::nested_total_hgl::impl_>(wiring_, pair_hgl);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::structs_hgl::m_

namespace hgl::demo_hgl::structs_hgl::m_::t_
{

void changing_a_sibling_field_does_not_publish_a_bid_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 13, 11};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::structs_hgl::m_::w_::bid_ticks_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, 11};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void an_atomic_quote_wakes_its_bid_projection_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, 11};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{12, 13, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::structs_hgl::m_::w_::atomic_bid_ticks_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{10, 10, 11};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void a_struct_delta_keeps_the_final_write_to_each_field_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, 11};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{12, ::std::nullopt, 14};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::structs_hgl::m_::w_::write_quote_fields_hgl(wiring_, argument_04_, argument_05_);
        struct held_07_
        {
            static void eval(::hgraph::In<"result", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::whole_value(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>(now_, ::std::move(whole_));
            }
        };
        const auto result_08_ = port_06_;
        ::hgraph::wire<held_07_>(wiring_, result_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1demo_1structs_1_1MarketQuote_1hgl(wiring_, result_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl{10, 12, {}}}, ::std::nullopt, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl{11, 14, {}}}};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
}

void a_struct_is_valid_once_one_field_is_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, false};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 10, ::std::nullopt, 12};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::structs_hgl::m_::w_::observe_quote_valid_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, true};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_struct_is_all_valid_once_every_field_is_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true, true};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, true, ::std::nullopt, false};
        const auto trace_04_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 10, ::std::nullopt, 12};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_05_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_04_, start_));
        const auto argument_06_ = input_01_;
        const auto argument_07_ = input_03_;
        const auto argument_08_ = input_05_;
        const auto port_09_ = ::hgl::demo_hgl::structs_hgl::m_::w_::observe_quote_all_valid_hgl(wiring_, argument_06_, argument_07_, argument_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, false, false, true};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_whole_struct_is_a_trace_cell_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1demo_1structs_1_1MarketQuote_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{10, 12}}}, ::std::nullopt, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::d_::MarketQuote_hgl{::std::nullopt, 13, {}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::structs_hgl::m_::w_::relay_quote_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::whole_value(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1demo_1structs_1_1MarketQuote_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{10, 12}}}, ::std::nullopt, ::hglrt::testing::Cell<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>{::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl{10, 13}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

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
                    whole_.emplace(::hglrt::whole_value(result_));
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
                    whole_.emplace(::hglrt::whole_value(result_));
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
                    whole_.emplace(::hglrt::whole_value(result_));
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
                    whole_.emplace(::hglrt::whole_value(result_));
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
                    whole_.emplace(::hglrt::nullable_value(result_));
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

void publication_establishes_validity_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 0, ::std::nullopt, 7};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, true, true, true};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::structs_hgl::m_::w_::observe_validity_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, true};
        ::hglrt::testing::expect_same(left_07_, right_08_);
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
                    whole_.emplace(::hglrt::nullable_value(result_));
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
                    whole_.emplace(::hglrt::nullable_value(result_));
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
                    whole_.emplace(::hglrt::checked_value(result_));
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
                    whole_.emplace(::hglrt::checked_value(result_));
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
                    whole_.emplace(::hglrt::nullable_value(result_));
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
                    whole_.emplace(::hglrt::checked_value(result_));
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
                    whole_.emplace(::hglrt::checked_value(result_));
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
