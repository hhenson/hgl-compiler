// The nodes that the compiler writes for a call that lends `out`, or a part of it,
// to a native that writes it, where the arguments are kept in order or the part is held
// (`part_alone`; FN-15, EXPR-2, ERR-17.3). `part_evaluations.rs` of `hgl_hgraph` holds them to what it writes, but
// for the indent and the `#line`s, and `lent_outputs_tests.cpp` compiles and runs them.

namespace whole_with_positions
{
// priced(x: i64, y: i64) -> i64 (node), module m, line 2
struct impl_
{
    static constexpr auto name = "m::priced";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::In<"y", ::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        ::hglrt::WholeEvaluation<decltype(out_)> whole_evaluation_{out_};
        whole_evaluation_.run([&](auto& out_) {
            // when, line 4 (TIME-3)
            {
                ::hglrt::publish(out_, 1);
                [&] { auto&& argument_00_ = out_; const ::hgraph::Int argument_01_ = [&]() -> decltype(auto) {
                const ::hglrt::CallSite call_site_{::std::source_location::current()}; return ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(::hglrt::checked_whole(x_hgl), ::hglrt::checked_whole(y_hgl));
                }(); const ::hgraph::Int argument_02_ = [&]() -> decltype(auto) {
                const ::hglrt::CallSite call_site_{::std::source_location::current()}; return ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(::hglrt::checked_whole(y_hgl), ::hglrt::checked_whole(x_hgl));
                }(); return [&]() -> decltype(auto) {
                const ::hglrt::CallSite call_site_{::std::source_location::current()}; return ::hglrt::fn_set_both(argument_00_, argument_01_, argument_02_);
                }(); }();
            }
        });
    }
};
}

namespace whole
{
// priced(x: i64, y: i64) -> i64 (node), module m, line 2
struct impl_
{
    static constexpr auto name = "m::priced";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::In<"y", ::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        ::hglrt::WholeEvaluation<decltype(out_)> whole_evaluation_{out_};
        whole_evaluation_.run([&](auto& out_) {
            // when, line 4 (TIME-3)
            {
                ::hglrt::publish(out_, 1);
                [&] { auto&& argument_00_ = out_; const ::hgraph::Int argument_01_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(::hglrt::checked_whole(x_hgl), ::hglrt::checked_whole(y_hgl)); const ::hgraph::Int argument_02_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(::hglrt::checked_whole(y_hgl), ::hglrt::checked_whole(x_hgl)); return ::hglrt::fn_set_both(argument_00_, argument_01_, argument_02_); }();
            }
        });
    }
};
}

namespace part_with_positions
{
// priced(x: i64, y: i64) -> tuple<i64, i64> (node), module m, line 2
struct impl_
{
    static constexpr auto name = "m::priced";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::In<"y", ::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> out_)
    {
        ::hglrt::PartsEvaluation<decltype(out_)> parts_evaluation_{out_};
        parts_evaluation_.run([&](auto& out_) {
            // when, line 4 (TIME-3)
            {
                ::hglrt::publish(::hglrt::child<0>(out_), 1);
                [&] { auto&& argument_00_ = ::hglrt::child<0>(out_); const ::hgraph::Int argument_01_ = [&]() -> decltype(auto) {
                const ::hglrt::CallSite call_site_{::std::source_location::current()}; return ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(::hglrt::checked_whole(x_hgl), ::hglrt::checked_whole(y_hgl));
                }(); const ::hgraph::Int argument_02_ = [&]() -> decltype(auto) {
                const ::hglrt::CallSite call_site_{::std::source_location::current()}; return ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(::hglrt::checked_whole(y_hgl), ::hglrt::checked_whole(x_hgl));
                }(); return [&]() -> decltype(auto) {
                const ::hglrt::CallSite call_site_{::std::source_location::current()}; return ::hglrt::fn_set_both(argument_00_, argument_01_, argument_02_);
                }(); }();
            }
        });
    }
};
}

namespace part
{
// priced(x: i64, y: i64) -> tuple<i64, i64> (node), module m, line 2
struct impl_
{
    static constexpr auto name = "m::priced";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::In<"y", ::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> out_)
    {
        ::hglrt::PartsEvaluation<decltype(out_)> parts_evaluation_{out_};
        parts_evaluation_.run([&](auto& out_) {
            // when, line 4 (TIME-3)
            {
                ::hglrt::publish(::hglrt::child<0>(out_), 1);
                [&] { auto&& argument_00_ = ::hglrt::child<0>(out_); const ::hgraph::Int argument_01_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(::hglrt::checked_whole(x_hgl), ::hglrt::checked_whole(y_hgl)); const ::hgraph::Int argument_02_ = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(::hglrt::checked_whole(y_hgl), ::hglrt::checked_whole(x_hgl)); return ::hglrt::fn_set_both(argument_00_, argument_01_, argument_02_); }();
            }
        });
    }
};
}

namespace part_alone
{
// priced(x: i64, y: i64) -> tuple<i64, i64> (node), module m, line 2
struct impl_
{
    static constexpr auto name = "m::priced";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::In<"y", ::hgraph::TS<::hgraph::Int>> y_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Int>>>> out_)
    {
        ::hglrt::PartsEvaluation<decltype(out_)> parts_evaluation_{out_};
        parts_evaluation_.run([&](auto& out_) {
            // when, line 4 (TIME-3)
            {
                ::hglrt::publish(::hglrt::child<0>(out_), 1);
                [&] { auto&& argument_00_ = ::hglrt::child<0>(out_); const ::hgraph::Int argument_01_ = ::hglrt::checked_whole(x_hgl); const ::hgraph::Int argument_02_ = ::hglrt::checked_whole(y_hgl); return ::hglrt::fn_set_both(argument_00_, argument_01_, argument_02_); }();
            }
        });
    }
};
}
