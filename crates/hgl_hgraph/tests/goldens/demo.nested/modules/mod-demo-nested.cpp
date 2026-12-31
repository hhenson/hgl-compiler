// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-nested.h"
#include <hglrt/testing.h>
#include "mod-core.h"

namespace hgl::demo_hgl::nested_hgl::m_
{

namespace n_::relay_pairs_hgl
{
// relay_pairs(pairs: list<tuple<i64, str>>) -> list<tuple<i64, str>> (node), module demo.nested, line 11
struct impl_
{
    static constexpr auto name = "demo.nested::relay_pairs";

    static void eval([[maybe_unused]] ::hgraph::In<"pairs", ::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> pairs_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> out_)
    {
        if (!((::hglrt::fn_is_active(pairs_hgl) && ::hglrt::ticked(pairs_hgl)))) return;
        // when, line 12 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(pairs_hgl));
            return;
        }
    }
};
}  // namespace n_::relay_pairs_hgl
namespace w_
{
// relay_pairs(pairs: list<tuple<i64, str>>) -> list<tuple<i64, str>> (node), module demo.nested, line 11
::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> relay_pairs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> pairs_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::relay_pairs_hgl::impl_>(wiring_, pairs_hgl);
}
}  // namespace w_

namespace n_::grow_pairs_hgl
{
// grow_pairs(step: i64) -> list<tuple<i64, str>> (node), module demo.nested, line 15
struct impl_
{
    static constexpr auto name = "demo.nested::grow_pairs";

    static void eval([[maybe_unused]] ::hgraph::In<"step", ::hgraph::TS<::hgraph::Int>> step_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> out_)
    {
        // when, line 16 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 0, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}});
                return;
            }
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 1, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hglrt::list_delta_of<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{1, ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{2, ::hgraph::Str{"b"}}, ::hglrt::set<::hgraph::Int>{})}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt));
                return;
            }
            [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str> renamed_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{::std::nullopt, ::hgraph::Str{"c"}}, ::hglrt::set<::hgraph::Int>{});
            ::hglrt::publish(out_, ::hglrt::list_delta_of<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{0, renamed_hgl}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt));
            return;
        }
    }
};
}  // namespace n_::grow_pairs_hgl
namespace w_
{
// grow_pairs(step: i64) -> list<tuple<i64, str>> (node), module demo.nested, line 15
::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> grow_pairs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::grow_pairs_hgl::impl_>(wiring_, step_hgl);
}
}  // namespace w_

namespace n_::relay_fixed_pairs_hgl
{
// relay_fixed_pairs(pairs: list<tuple<i64, str>, 2>) -> list<tuple<i64, str>, 2> (node), module demo.nested, line 47
struct impl_
{
    static constexpr auto name = "demo.nested::relay_fixed_pairs";

    static void start([[maybe_unused]] ::hgraph::In<"hgl.designation.input.0", ::hgraph::REF<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_0_)
    {
        ::hglrt::fn_activate(input_observer_0_);
    }

    static void eval([[maybe_unused]] ::hgraph::In<"pairs", ::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>> pairs_hgl, [[maybe_unused]] ::hgraph::In<"hgl.designation.input.0", ::hgraph::REF<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_observer_0_, [[maybe_unused]] ::hgraph::In<"hgl.designation.count.0", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> input_count_0_, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>> out_)
    {
        [[maybe_unused]] const bool input_held_0_ = ((input_count_0_.valid() ? static_cast<::hgraph::Int>(input_count_0_.value()) : ::hgraph::Int{0}) - (input_observer_0_.modified() ? 1 : 0)) > 0;
        if (!((::hglrt::fn_is_active(pairs_hgl) && ::hglrt::fn_modified(pairs_hgl, input_observer_0_, input_held_0_)))) return;
        // when, line 48 (TIME-3)
        if (::hglrt::fn_all_valid(pairs_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(pairs_hgl));
            return;
        }
    }
};
}  // namespace n_::relay_fixed_pairs_hgl
namespace w_
{
// relay_fixed_pairs(pairs: list<tuple<i64, str>, 2>) -> list<tuple<i64, str>, 2> (node), module demo.nested, line 47
::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>> relay_fixed_pairs_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>> pairs_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::relay_fixed_pairs_hgl::impl_>(wiring_, pairs_hgl, pairs_hgl, ::hglrt::DesignationCount<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>>::wire(wiring_, pairs_hgl));
}
}  // namespace w_

namespace n_::set_fixed_pair_hgl
{
// set_fixed_pair(slot: i64, value: i64) -> list<tuple<i64, str>, 2> (node), module demo.nested, line 51
struct impl_
{
    static constexpr auto name = "demo.nested::set_fixed_pair";

    static void eval([[maybe_unused]] ::hgraph::In<"slot", ::hgraph::TS<::hgraph::Int>> slot_hgl, [[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>> out_)
    {
        // when, line 52 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::list_delta_of<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{::hglrt::checked_whole(slot_hgl), ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{::hglrt::checked_whole(value_hgl), ::hgraph::Str{"x"}}, ::hglrt::set<::hgraph::Int>{})}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt));
            return;
        }
    }
};
}  // namespace n_::set_fixed_pair_hgl
namespace w_
{
// set_fixed_pair(slot: i64, value: i64) -> list<tuple<i64, str>, 2> (node), module demo.nested, line 51
::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>> set_fixed_pair_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> slot_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::set_fixed_pair_hgl::impl_>(wiring_, slot_hgl, value_hgl);
}
}  // namespace w_

namespace n_::relay_tagged_hgl
{
// relay_tagged(tagged: tuple<list<i64>, bool>) -> tuple<list<i64>, bool> (node), module demo.nested, line 66
struct impl_
{
    static constexpr auto name = "demo.nested::relay_tagged";

    static void eval([[maybe_unused]] ::hgraph::In<"tagged", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> tagged_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> out_)
    {
        if (!((::hglrt::fn_is_active(tagged_hgl) && ::hglrt::ticked(tagged_hgl)))) return;
        // when, line 67 (TIME-3)
        if (::hglrt::fn_all_valid(tagged_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(tagged_hgl));
            return;
        }
    }
};
}  // namespace n_::relay_tagged_hgl
namespace w_
{
// relay_tagged(tagged: tuple<list<i64>, bool>) -> tuple<list<i64>, bool> (node), module demo.nested, line 66
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> relay_tagged_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> tagged_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::relay_tagged_hgl::impl_>(wiring_, tagged_hgl);
}
}  // namespace w_

namespace n_::retag_hgl
{
// retag(step: i64) -> tuple<list<i64>, bool> (node), module demo.nested, line 70
struct impl_
{
    static constexpr auto name = "demo.nested::retag";

    static void eval([[maybe_unused]] ::hgraph::In<"step", ::hgraph::TS<::hgraph::Int>> step_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> out_)
    {
        // when, line 71 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 0, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{1, 2}, true});
                return;
            }
            [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>, ::hgraph::Bool> longer_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>, ::hgraph::Bool>>(::std::tuple<::std::optional<::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>, ::std::optional<::hgraph::Bool>>{::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{2, 7}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt), ::std::nullopt}, ::hglrt::set<::hgraph::Int>{});
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 1, 0.0, 0.0))
            {
                ::hglrt::publish(out_, longer_hgl);
                return;
            }
            ::hglrt::publish(out_, ::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{}, false});
            return;
        }
    }
};
}  // namespace n_::retag_hgl
namespace w_
{
// retag(step: i64) -> tuple<list<i64>, bool> (node), module demo.nested, line 70
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> retag_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::retag_hgl::impl_>(wiring_, step_hgl);
}
}  // namespace w_

namespace n_::relay_book_hgl
{
// relay_book(book: dict<str, tuple<i64, str>>) -> dict<str, tuple<i64, str>> (node), module demo.nested, line 93
struct impl_
{
    static constexpr auto name = "demo.nested::relay_book";

    static void eval([[maybe_unused]] ::hgraph::In<"book", ::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> book_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> out_)
    {
        // when, line 94 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(book_hgl));
            return;
        }
    }
};
}  // namespace n_::relay_book_hgl
namespace w_
{
// relay_book(book: dict<str, tuple<i64, str>>) -> dict<str, tuple<i64, str>> (node), module demo.nested, line 93
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> relay_book_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> book_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::relay_book_hgl::impl_>(wiring_, book_hgl);
}
}  // namespace w_

namespace n_::edit_book_hgl
{
// edit_book(step: i64) -> dict<str, tuple<i64, str>> (node), module demo.nested, line 97
struct impl_
{
    static constexpr auto name = "demo.nested::edit_book";

    static void eval([[maybe_unused]] ::hgraph::In<"step", ::hgraph::TS<::hgraph::Int>> step_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> out_)
    {
        // when, line 98 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 0, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}, {::hgraph::Str{"y"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}));
                return;
            }
            [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str> renamed_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{::std::nullopt, ::hgraph::Str{"c"}}, ::hglrt::set<::hgraph::Int>{});
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 1, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hglrt::dict_delta<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::dict_of<::hgraph::Str, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, renamed_hgl}}), ::hglrt::set<::hgraph::Str>{}});
                return;
            }
            ::hglrt::publish(out_, ::hglrt::dict_delta<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::dict<::hgraph::Str, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>{}, ::hglrt::set<::hgraph::Str>{::hgraph::Str{"y"}}});
            return;
        }
    }
};
}  // namespace n_::edit_book_hgl
namespace w_
{
// edit_book(step: i64) -> dict<str, tuple<i64, str>> (node), module demo.nested, line 97
::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> edit_book_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::edit_book_hgl::impl_>(wiring_, step_hgl);
}
}  // namespace w_

namespace n_::relay_basket_hgl
{
// relay_basket(basket: Basket) -> Basket (node), module demo.nested, line 133
struct impl_
{
    static constexpr auto name = "demo.nested::relay_basket";

    static void eval([[maybe_unused]] ::hgraph::In<"basket", ::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> basket_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> out_)
    {
        if (!((::hglrt::fn_is_active(basket_hgl) && ::hglrt::ticked(basket_hgl)))) return;
        // when, line 134 (TIME-3)
        if (::hglrt::fn_all_valid(basket_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(basket_hgl));
            return;
        }
    }
};
}  // namespace n_::relay_basket_hgl
namespace w_
{
// relay_basket(basket: Basket) -> Basket (node), module demo.nested, line 133
::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> relay_basket_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> basket_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::relay_basket_hgl::impl_>(wiring_, basket_hgl);
}
}  // namespace w_

namespace n_::fill_hgl
{
// fill(step: i64) -> Basket (node), module demo.nested, line 137
struct impl_
{
    static constexpr auto name = "demo.nested::fill";

    static void eval([[maybe_unused]] ::hgraph::In<"step", ::hgraph::TS<::hgraph::Int>> step_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> out_)
    {
        // when, line 138 (TIME-3)
        {
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 0, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{1, 2}});
                return;
            }
            if (::hglrt::eq__i64_i64_f64_f64(::hglrt::checked_whole(step_hgl), 1, 0.0, 0.0))
            {
                ::hglrt::publish(out_, ::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl{::std::nullopt, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{2, 3}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt), {}});
                return;
            }
            ::hglrt::publish(out_, ::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl{::std::nullopt, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict<::hgraph::Int, ::hgraph::Int>{}, ::hglrt::set<::hgraph::Int>{}, 0), {}});
            return;
        }
    }
};
}  // namespace n_::fill_hgl
namespace w_
{
// fill(step: i64) -> Basket (node), module demo.nested, line 137
::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> fill_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> step_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::fill_hgl::impl_>(wiring_, step_hgl);
}
}  // namespace w_

// total(basket: Basket) -> i64 (`const fn`), module demo.nested, line 145
::hgraph::Int total_hgl([[maybe_unused]] const ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl& basket_hgl)
{
    [[maybe_unused]] ::hgraph::Int sum_hgl = 0;
    for (const ::hgraph::Int& count_hgl : (basket_hgl).counts_hgl)
    {
        sum_hgl = ::hglrt::add__i64_i64(sum_hgl, count_hgl);
    }
    return sum_hgl;
}

namespace n_::summed_hgl
{
// summed(basket: Basket) -> i64 (node), module demo.nested, line 153
struct impl_
{
    static constexpr auto name = "demo.nested::summed";

    static void eval([[maybe_unused]] ::hgraph::In<"basket", ::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> basket_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        if (!((::hglrt::fn_is_active(basket_hgl) && ::hglrt::ticked(basket_hgl)))) return;
        // when, line 154 (TIME-3)
        if (::hglrt::fn_all_valid(basket_hgl))
        {
            ::hglrt::publish(out_, ::hgl::demo_hgl::nested_hgl::m_::total_hgl(::hglrt::checked_whole(basket_hgl)));
            return;
        }
    }
};
}  // namespace n_::summed_hgl
namespace w_
{
// summed(basket: Basket) -> i64 (node), module demo.nested, line 153
::hgraph::Port<::hgraph::TS<::hgraph::Int>> summed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> basket_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::summed_hgl::impl_>(wiring_, basket_hgl);
}
}  // namespace w_

namespace n_::first_pair_hgl
{
// first_pair(pairs: list<tuple<i64, str>>) -> tuple<i64, str> (graph), module demo.nested, line 181
struct impl_
{
    static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> pairs_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.nested::first_pair", call_site_};
        return body_(wiring_, pairs_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> pairs_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::element_port(pairs_hgl, 0);
    }
};
}  // namespace n_::first_pair_hgl
namespace w_
{
// first_pair(pairs: list<tuple<i64, str>>) -> tuple<i64, str> (graph), module demo.nested, line 181
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> first_pair_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> pairs_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::nested_hgl::m_::n_::first_pair_hgl::impl_::compose(wiring_, pairs_hgl, call_site_);
}
}  // namespace w_

namespace n_::second_relayed_hgl
{
// second_relayed(pairs: list<tuple<i64, str>>) -> tuple<i64, str> (graph), module demo.nested, line 183
struct impl_
{
    static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> pairs_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.nested::second_relayed", call_site_};
        return body_(wiring_, pairs_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> pairs_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_pairs_hgl(wiring_, pairs_hgl);
        return ::hglrt::element_port(port_00_, 1);
    }
};
}  // namespace n_::second_relayed_hgl
namespace w_
{
// second_relayed(pairs: list<tuple<i64, str>>) -> tuple<i64, str> (graph), module demo.nested, line 183
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> second_relayed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> pairs_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::nested_hgl::m_::n_::second_relayed_hgl::impl_::compose(wiring_, pairs_hgl, call_site_);
}
}  // namespace w_

namespace n_::entry_x_hgl
{
// entry_x(book: dict<str, tuple<i64, str>>) -> tuple<i64, str> (graph), module demo.nested, line 192
struct impl_
{
    // The entry of a dictionary its key selects, on line 192: a
    // designation of it (EXPR-7, TIME-10).
    struct selected_00_
    {
        static constexpr auto name = "demo.nested:entry";
        static void start(::hgraph::State<::hglrt::EntryWatch> state_) { state_.set(::hglrt::EntryWatch{}); }
        static void eval(::hgraph::In<"dictionary", ::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>, ::hgraph::InputActivity::Structural, ::hgraph::InputValidity::Unchecked> dictionary_, ::hgraph::In<"key", ::hgraph::TS<::hgraph::Str>, ::hgraph::InputValidity::Unchecked> key_, ::hgraph::State<::hglrt::EntryWatch> state_, ::hgraph::Out<::hgraph::REF<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> out_)
        {
            ::hglrt::select_entry(dictionary_, key_, state_.modify(), out_);
        }
    };

    static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> book_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.nested::entry_x", call_site_};
        return body_(wiring_, book_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> book_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_book_hgl(wiring_, book_hgl);
        const auto port_02_ = ::hglrt::constant<::hgraph::Str>(wiring_, ::hgraph::Str{"x"});
        return ::hgraph::wire<selected_00_>(wiring_, port_01_, port_02_).as<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>();
    }
};
}  // namespace n_::entry_x_hgl
namespace w_
{
// entry_x(book: dict<str, tuple<i64, str>>) -> tuple<i64, str> (graph), module demo.nested, line 192
::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>> entry_x_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> book_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::nested_hgl::m_::n_::entry_x_hgl::impl_::compose(wiring_, book_hgl, call_site_);
}
}  // namespace w_

namespace n_::counted_hgl
{
// counted(const basket: Basket, tick: i64) -> i64 (node), module demo.nested, line 200
struct impl_
{
    static constexpr auto name = "demo.nested::counted";

    static void eval([[maybe_unused]] ::hgraph::Scalar<"basket", ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl> basket_hgl, [[maybe_unused]] ::hgraph::In<"tick", ::hgraph::TS<::hgraph::Int>> tick_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 201 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::checked_whole(tick_hgl), ::hgl::demo_hgl::nested_hgl::m_::total_hgl(basket_hgl.value())));
            return;
        }
    }
};
}  // namespace n_::counted_hgl
namespace w_
{
// counted(const basket: Basket, tick: i64) -> i64 (node), module demo.nested, line 200
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counted_hgl(::hgraph::Wiring& wiring_, const ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl& basket_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> tick_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::counted_hgl::impl_>(wiring_, basket_hgl, tick_hgl);
}
}  // namespace w_

namespace n_::counted_all_hgl
{
// counted_all(const baskets: list<Basket>, tick: i64) -> i64 (node), module demo.nested, line 204
struct impl_
{
    static constexpr auto name = "demo.nested::counted_all";

    static void eval([[maybe_unused]] ::hgraph::Scalar<"baskets", ::hglrt::list<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>> baskets_hgl, [[maybe_unused]] ::hgraph::In<"tick", ::hgraph::TS<::hgraph::Int>> tick_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 205 (TIME-3)
        {
            [[maybe_unused]] ::hgraph::Int sum_hgl = ::hglrt::checked_whole(tick_hgl);
            for (const ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl& basket_hgl : baskets_hgl.value())
            {
                sum_hgl = ::hglrt::add__i64_i64(sum_hgl, ::hgl::demo_hgl::nested_hgl::m_::total_hgl(basket_hgl));
            }
            ::hglrt::publish(out_, sum_hgl);
            return;
        }
    }
};
}  // namespace n_::counted_all_hgl
namespace w_
{
// counted_all(const baskets: list<Basket>, tick: i64) -> i64 (node), module demo.nested, line 204
::hgraph::Port<::hgraph::TS<::hgraph::Int>> counted_all_hgl(::hgraph::Wiring& wiring_, const ::hglrt::list<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>& baskets_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> tick_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::counted_all_hgl::impl_>(wiring_, baskets_hgl, tick_hgl);
}
}  // namespace w_

namespace n_::stored_hgl
{
// stored(value: i64) -> i64 (node), module demo.nested, line 220
struct impl_
{
    static constexpr auto name = "demo.nested::stored";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_, [[maybe_unused]] ::hgraph::GlobalStateView capability_01_)
    {
        [[maybe_unused]] const ::hglrt::GlobalState global_state_hgl{capability_01_};
        // when, line 222 (TIME-3)
        {
            [&] { const ::hglrt::GlobalState& argument_00_ = global_state_hgl; const ::hgraph::Str argument_01_ = ::hgraph::Str{"basket"}; const ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl argument_02_ = ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{::hglrt::checked_whole(value_hgl), 1}}; return ::hglrt::put_GlobalState_str_V<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>(argument_00_, ::hglrt::checked_store_key(argument_01_), argument_02_); }();
            ::hglrt::publish(out_, ::hgl::demo_hgl::nested_hgl::m_::total_hgl(::hglrt::require_result(::hglrt::get_store_result<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{"basket"})), ::std::source_location::current())));
            return;
        }
    }
};
}  // namespace n_::stored_hgl
namespace w_
{
// stored(value: i64) -> i64 (node), module demo.nested, line 220
::hgraph::Port<::hgraph::TS<::hgraph::Int>> stored_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::nested_hgl::m_::n_::stored_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

}  // namespace hgl::demo_hgl::nested_hgl::m_

namespace hgl::demo_hgl::nested_hgl::m_::t_
{

void a_list_of_tuples_is_relayed_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1tuple_1i64_1_1str_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{3, ::hgraph::Str{"c"}}}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_pairs_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1tuple_1i64_1_1str_1_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{3, ::hgraph::Str{"c"}}}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_list_of_tuples_is_published_by_a_delta_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str> renamed_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{::std::nullopt, ::hgraph::Str{"c"}}, ::hglrt::set<::hgraph::Int>{});
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 1, 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::grow_pairs_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1tuple_1i64_1_1str_1_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{1, ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{2, ::hgraph::Str{"b"}}, ::hglrt::set<::hgraph::Int>{})}}), ::hglrt::set<::hgraph::Int>{}, 2)}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{0, renamed_hgl}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt)}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_list_of_tuples_replays_its_deltas_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str> renamed_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{::std::nullopt, ::hgraph::Str{"c"}}, ::hglrt::set<::hgraph::Int>{});
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1tuple_1i64_1_1str_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{0, renamed_hgl}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt)}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{5, ::hgraph::Str{"e"}}}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_pairs_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1tuple_1i64_1_1str_1_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"c"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{5, ::hgraph::Str{"e"}}}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_fixed_list_of_tuples_is_relayed_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1tuple_1i64_1_1str_1_1_12_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::hglrt::testing::Cell<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::hglrt::testing::Whole<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_fixed_pairs_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1tuple_1i64_1_1str_1_1_12_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::hglrt::testing::Cell<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::hglrt::testing::Whole<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_fixed_list_of_tuples_is_published_by_a_delta_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_09_ = ::hglrt::testing::evaluate<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{0, 1};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{5, 6};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::nested_hgl::m_::w_::set_fixed_pair_hgl(wiring_, argument_04_, argument_05_);
        struct held_07_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>, 2>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>(now_, ::std::move(whole_));
            }
        };
        const auto result_08_ = port_06_;
        ::hgraph::wire<held_07_>(wiring_, result_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1list_1tuple_1i64_1_1str_1_1_12_1_1hgl(wiring_, result_08_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_010_ = ::hglrt::testing::Dense<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::hglrt::testing::Cell<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::std::in_place_index<0>, ::hglrt::list_delta_of<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>(::hglrt::dict_of<::hgraph::Int, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{0, ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{5, ::hgraph::Str{"x"}}, ::hglrt::set<::hgraph::Int>{})}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt)}, ::hglrt::testing::Cell<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::hglrt::testing::Whole<::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>{::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>{::std::tuple<::hgraph::Int, ::hgraph::Str>{5, ::hgraph::Str{"x"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{6, ::hgraph::Str{"x"}}}}}};
        ::hglrt::testing::expect_same(left_09_, right_010_);
    }();
}

void a_tuple_of_a_list_is_relayed_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1tuple_1list_1i64_1_1_1bool_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{1, 2}, true}}}, ::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{3}, false}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_tagged_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1tuple_1list_1i64_1_1_1bool_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{1, 2}, true}}}, ::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{3}, false}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_tuple_of_a_list_is_published_by_a_delta_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 1, 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::retag_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1tuple_1list_1i64_1_1_1bool_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{1, 2}, true}}}, ::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{1, 2, 7}, true}}}, ::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{}, false}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_tuple_of_a_list_replays_its_cells_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>, ::hgraph::Bool> longer_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>, ::hglrt::list_delta<::hglrt::list<::hgraph::Int>>, ::hgraph::Bool>>(::std::tuple<::std::optional<::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>, ::std::optional<::hgraph::Bool>>{::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{1, 9}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt), ::std::nullopt}, ::hglrt::set<::hgraph::Int>{});
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1tuple_1list_1i64_1_1_1bool_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{1, 2, 3}, true}}}, ::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{longer_hgl}, ::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{}, false}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_tagged_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Bool>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1tuple_1list_1i64_1_1_1bool_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{1, 2, 3}, true}}}, ::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{1, 9, 3}, true}}}, ::hglrt::testing::Cell<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::hglrt::testing::Whole<::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>>{::std::tuple<::hglrt::list<::hgraph::Int>, ::hgraph::Bool>{::hglrt::list<::hgraph::Int>{}, false}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_dictionary_of_tuples_is_relayed_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1tuple_1i64_1_1str_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}, {::hgraph::Str{"y"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"y"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{3, ::hgraph::Str{"c"}}}})}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_book_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1dict_1str_1_1tuple_1i64_1_1str_1_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}, {::hgraph::Str{"y"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"y"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{3, ::hgraph::Str{"c"}}}})}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_dictionary_of_tuples_is_published_by_a_delta_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str> renamed_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{::std::nullopt, ::hgraph::Str{"c"}}, ::hglrt::set<::hgraph::Int>{});
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 1, 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::edit_book_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1dict_1str_1_1tuple_1i64_1_1str_1_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}, {::hgraph::Str{"y"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}})}, ::hglrt::dict_delta<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::dict_of<::hgraph::Str, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, renamed_hgl}}), ::hglrt::set<::hgraph::Str>{}}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"c"}}}})}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_dictionary_of_tuples_replays_its_deltas_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str> renamed_hgl = ::hglrt::tuple_delta_of<::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>(::std::tuple<::std::optional<::hgraph::Int>, ::std::optional<::hgraph::Str>>{::std::nullopt, ::hgraph::Str{"c"}}, ::hglrt::set<::hgraph::Int>{});
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1tuple_1i64_1_1str_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}, {::hgraph::Str{"y"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}})}, ::hglrt::dict_delta<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::dict_of<::hgraph::Str, ::hglrt::tuple_delta<::std::tuple<::hgraph::Int, ::hgraph::Str>, ::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, renamed_hgl}}), ::hglrt::set<::hgraph::Str>{::hgraph::Str{"y"}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_book_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1dict_1str_1_1tuple_1i64_1_1str_1_1_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}, {::hgraph::Str{"y"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"c"}}}})}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_struct_with_a_list_field_is_relayed_whole_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1demo_1nested_1_1Basket_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{1, 2}}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"c"}, ::hglrt::list<::hgraph::Int>{}}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::relay_basket_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1demo_1nested_1_1Basket_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{1, 2}}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"c"}, ::hglrt::list<::hgraph::Int>{}}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_struct_with_a_list_field_is_published_by_a_delta_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{0, 1, 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::fill_hgl(wiring_, input_00_);
        struct held_02_
        {
            static void eval(::hgraph::In<"result", ::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> result_, ::hgraph::DateTime now_)
            {
                if (!::hglrt::fn_modified(result_))
                {
                    return;
                }
                ::std::optional<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl> whole_;
                const auto before_ = ::hglrt::failures_raised();
                try
                {
                    whole_.emplace(::hglrt::checked_whole(result_));
                }
                catch (const ::hglrt::Failure&)
                {
                    ::hglrt::discard_handled_failure(before_);
                }
                ::hglrt::testing::hold<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>(now_, ::std::move(whole_));
            }
        };
        const auto result_03_ = port_01_;
        ::hgraph::wire<held_02_>(wiring_, result_03_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1demo_1nested_1_1Basket_1hgl(wiring_, result_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{1, 2}}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl{::std::nullopt, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{2, 3}}), ::hglrt::set<::hgraph::Int>{}, 3), {}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{}}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_struct_with_a_list_field_replays_its_cells_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::NominalTSB<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl, ::hgraph::Field<"name", ::hgraph::TS<::hgraph::Str>>, ::hgraph::Field<"counts", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1demo_1nested_1_1Basket_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{1, 2}}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::d_::Basket_hgl{::std::nullopt, ::hglrt::list_delta_of<::hglrt::list<::hgraph::Int>>(::hglrt::dict_of<::hgraph::Int, ::hgraph::Int>({{0, 5}}), ::hglrt::set<::hgraph::Int>{}, ::std::nullopt), {}}}, ::hglrt::testing::Cell<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hglrt::testing::Whole<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{4}}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::summed_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 7, 4};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void a_child_of_a_list_of_tuples_is_wired_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::std::tuple<::hgraph::Int, ::hgraph::Str>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1tuple_1i64_1_1str_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{3, ::hgraph::Str{"c"}}}}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::first_pair_hgl(wiring_, input_00_);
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
        const auto right_05_ = ::hglrt::testing::Dense<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}, ::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}, ::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{3, ::hgraph::Str{"c"}}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::std::tuple<::hgraph::Int, ::hgraph::Str>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSL<::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> input_06_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1list_1tuple_1i64_1_1str_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{3, ::hgraph::Str{"c"}}}}}, ::hglrt::testing::Cell<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{4, ::hgraph::Str{"d"}}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{5, ::hgraph::Str{"e"}}}}}}, start_));
        const auto port_07_ = ::hgl::demo_hgl::nested_hgl::m_::w_::second_relayed_hgl(wiring_, input_06_);
        struct held_08_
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
        const auto result_09_ = port_07_;
        ::hgraph::wire<held_08_>(wiring_, result_09_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1tuple_1i64_1_1str_1_1hgl(wiring_, result_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::nullopt, ::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}}, ::std::nullopt, ::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{5, ::hgraph::Str{"e"}}}}};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
}

void a_key_child_of_a_dictionary_of_tuples_is_wired_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::std::tuple<::hgraph::Int, ::hgraph::Str>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TSD<::hgraph::Str, ::hgraph::UnNamedTSB<::hgraph::Field<"0", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"1", ::hgraph::TS<::hgraph::Str>>>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1dict_1str_1_1tuple_1i64_1_1str_1_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"y"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{2, ::hgraph::Str{"b"}}}})}, ::hglrt::testing::Whole<::hglrt::dict<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>>{::hglrt::dict_of<::hgraph::Str, ::std::tuple<::hgraph::Int, ::hgraph::Str>>({{::hgraph::Str{"x"}, ::std::tuple<::hgraph::Int, ::hgraph::Str>{3, ::hgraph::Str{"c"}}}})}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::entry_x_hgl(wiring_, input_00_);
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
        const auto right_05_ = ::hglrt::testing::Dense<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{1, ::hgraph::Str{"a"}}}}, ::std::nullopt, ::hglrt::testing::Cell<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::hglrt::testing::Whole<::std::tuple<::hgraph::Int, ::hgraph::Str>>{::std::tuple<::hgraph::Int, ::hgraph::Str>{3, ::hgraph::Str{"c"}}}}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_struct_with_a_list_field_is_a_configuration_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl argument_00_ = ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{1, 2, 3}};
        const auto trace_01_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_02_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_01_, start_));
        const ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl argument_03_ = argument_00_;
        const auto argument_04_ = input_02_;
        const auto port_05_ = ::hgl::demo_hgl::nested_hgl::m_::w_::counted_hgl(wiring_, argument_03_, argument_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{7, 8};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_014_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hglrt::list<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl> argument_08_ = ::hglrt::list<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl>{::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"b"}, ::hglrt::list<::hgraph::Int>{1}}, ::hgl::demo_hgl::nested_hgl::m_::Basket_hgl{::hgraph::Str{"c"}, ::hglrt::list<::hgraph::Int>{4}}};
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hglrt::list<::hgl::demo_hgl::nested_hgl::m_::Basket_hgl> argument_011_ = argument_08_;
        const auto argument_012_ = input_010_;
        const auto port_013_ = ::hgl::demo_hgl::nested_hgl::m_::w_::counted_all_hgl(wiring_, argument_011_, argument_012_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_013_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Int>{6};
        ::hglrt::testing::expect_same(left_014_, right_015_);
    }();
}

void a_struct_with_a_list_field_is_stored_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 5}, start_));
        const auto port_01_ = ::hgl::demo_hgl::nested_hgl::m_::w_::stored_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 6};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

}  // namespace hgl::demo_hgl::nested_hgl::m_::t_
