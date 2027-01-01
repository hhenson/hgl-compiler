// Written by the hgl compiler for hgraph's C++ API. Do not edit.
#include "mod-demo-lifting.h"
#include <hglrt/testing.h>
#include <hgraph/types/subgraph_wiring.h>
#include "mod-core.h"

namespace hgl::demo_hgl::lifting_hgl::m_
{

// scaled(value: i64, factor: i64 = ..., offset: i64 = ...) -> i64 (`const fn`), module demo.lifting, line 8
::hgraph::Int scaled_hgl([[maybe_unused]] ::hgraph::Int value_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl, [[maybe_unused]] ::hgraph::Int offset_hgl)
{
    return ::hglrt::add__i64_i64(::hglrt::mul__i64_i64(value_hgl, factor_hgl), offset_hgl);
}

// multiplied(value: i64, const factor: i64) -> i64 (`const fn`), module demo.lifting, line 12
::hgraph::Int multiplied_hgl([[maybe_unused]] ::hgraph::Int value_hgl, [[maybe_unused]] ::hgraph::Int factor_hgl)
{
    return ::hglrt::mul__i64_i64(value_hgl, factor_hgl);
}

namespace n_::scaled_by_hgl
{
// scaled_by(value: i64, factor: i64) -> i64 (graph), module demo.lifting, line 16
struct impl_
{
    // The call of `scaled` on line 17, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:scaled";
        static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::In<"factor", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> input_00_, [[maybe_unused]] ::hgraph::Scalar<"offset", ::hgraph::Int> offset_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            [[maybe_unused]] const ::hgraph::Int factor_hgl = ::hglrt::fn_valid(input_00_) ? ::hgraph::Int{::hglrt::checked_whole(input_00_)} : ::hgraph::Int{2};
            ::hglrt::publish(out_, ::hgl::demo_hgl::lifting_hgl::m_::scaled_hgl(::hglrt::checked_whole(value_hgl), factor_hgl, offset_hgl.value()));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> factor_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::scaled_by", call_site_};
        return body_(wiring_, value_hgl, factor_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> factor_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<lifted_01_>(wiring_, value_hgl, factor_hgl, static_cast<::hgraph::Int>(0));
    }
};
}  // namespace n_::scaled_by_hgl
namespace w_
{
// scaled_by(value: i64, factor: i64) -> i64 (graph), module demo.lifting, line 16
::hgraph::Port<::hgraph::TS<::hgraph::Int>> scaled_by_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> factor_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::scaled_by_hgl::impl_::compose(wiring_, value_hgl, factor_hgl, call_site_);
}
}  // namespace w_

// check(value: i64) (`const fn`), module demo.lifting, line 22
void check_hgl([[maybe_unused]] ::hgraph::Int value_hgl)
{
    [[maybe_unused]] const ::hgraph::Int quotient_hgl = ::hglrt::floordiv__i64_i64<::hglrt::ZeroPolicy::fail>(1, value_hgl);
}

namespace n_::checked_hgl
{
// checked(value: i64) (graph), module demo.lifting, line 26
struct impl_
{
    // The call of `check` on line 27, lifted (FN-6).
    struct lifted_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:check";
        static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            ::hgl::demo_hgl::lifting_hgl::m_::check_hgl(::hglrt::checked_whole(value_hgl));
        }
    };

    static void compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::checked", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static void body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        ::hglrt::shared_node<lifted_00_>(wiring_, value_hgl);
    }
};
}  // namespace n_::checked_hgl
namespace w_
{
// checked(value: i64) (graph), module demo.lifting, line 26
void checked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    ::hgl::demo_hgl::lifting_hgl::m_::n_::checked_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::describe_hgl
{
// describe(failure: error, sample: i64) -> str (node), module demo.lifting, line 31
struct impl_
{
    static constexpr auto name = "demo.lifting::describe";

    static void eval([[maybe_unused]] ::hgraph::In<"failure", ::hgraph::TS<::hglrt::error>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> failure_hgl, [[maybe_unused]] ::hgraph::In<"sample", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> sample_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 32 (TIME-3)
        if (::hglrt::fn_modified(sample_hgl))
        {
            if (::hglrt::fn_valid(failure_hgl))
            {
                [[maybe_unused]] const ::std::optional<::hgraph::Str> code_hgl = (::hglrt::checked_whole(failure_hgl)).code;
                if ((!code_hgl.has_value()))
                {
                    ::hglrt::publish(out_, ::hgraph::Str{"uncoded"});
                    return;
                }
                if (::hglrt::fn_modified(failure_hgl))
                {
                    ::hglrt::publish(out_, (*code_hgl));
                    return;
                }
                ::hglrt::publish(out_, ::hgraph::Str{"retained"});
                return;
            }
            ::hglrt::publish(out_, ::hgraph::Str{"clear"});
            return;
        }
    }
};
}  // namespace n_::describe_hgl
namespace w_
{
// describe(failure: error, sample: i64) -> str (node), module demo.lifting, line 31
::hgraph::Port<::hgraph::TS<::hgraph::Str>> describe_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::error>> failure_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> sample_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::describe_hgl::impl_>(wiring_, failure_hgl, sample_hgl);
}
}  // namespace w_

namespace n_::checked_errors_hgl
{
// checked_errors(value: i64) -> str (graph), module demo.lifting, line 43
struct impl_
{
    // The call of `check` on line 44, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:check";
        static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl)
        {
            ::hgl::demo_hgl::lifting_hgl::m_::check_hgl(::hglrt::checked_whole(value_hgl));
        }
    };

    // The `capture` of `check` on line 44 (ERR-7): the graph the
    // library's boundary evaluates as its child.
    struct captured_02_
    {
        static constexpr auto name = "demo.lifting:capture(check)";
        static void compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_)
        {
            ::hglrt::shared_node<lifted_01_>(wiring_, input_00_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::checked_errors", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const auto boundary_hgl = ::hglrt::keep(wiring_, ::hglrt::capture<captured_02_>(wiring_, value_hgl));
        const auto port_03_ = ::hglrt::captured_error(boundary_hgl);
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::describe_hgl(wiring_, port_03_, value_hgl);
    }
};
}  // namespace n_::checked_errors_hgl
namespace w_
{
// checked_errors(value: i64) -> str (graph), module demo.lifting, line 43
::hgraph::Port<::hgraph::TS<::hgraph::Str>> checked_errors_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::checked_errors_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

// attempt(value: i64) -> result<i64, error> (`const fn`), module demo.lifting, line 50
::hglrt::result<::hgraph::Int> attempt_hgl([[maybe_unused]] ::hgraph::Int value_hgl)
{
    if (::hgl::core_hgl::m_::c_::i_::lt_1_1T_1T_1hgl_d113_::of_i64_hgl(value_hgl, 0))
    {
        return ::hglrt::result<::hgraph::Int>{::std::unexpect, ::hglrt::make_error(::hgraph::Str{"negative input"}, ::hgraph::Str{"numeric.out_of_range"})};
    }
    return ::hglrt::result<::hgraph::Int>{::hglrt::mul__i64_i64(value_hgl, 10)};
}

namespace n_::raised_hgl
{
// raised(value: i64) -> i64 (node), module demo.lifting, line 55
struct impl_
{
    static constexpr auto name = "demo.lifting::raised";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 56 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::require_result(::hgl::demo_hgl::lifting_hgl::m_::attempt_hgl(::hglrt::checked_whole(value_hgl)), ::std::source_location::current()));
            return;
        }
    }
};
}  // namespace n_::raised_hgl
namespace w_
{
// raised(value: i64) -> i64 (node), module demo.lifting, line 55
::hgraph::Port<::hgraph::TS<::hgraph::Int>> raised_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::raised_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::returned_hgl
{
// returned(value: i64) -> result<i64, error> (node), module demo.lifting, line 59
struct impl_
{
    static constexpr auto name = "demo.lifting::returned";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::UnNamedTSB<::hgraph::Field<"whole", ::hgraph::TS<::hglrt::result<::hgraph::Int>>>, ::hgraph::Field<"success", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<"nullable", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>>> result_out_, [[maybe_unused]] ::hgraph::Scalar<"hgl.result.form", ::hgraph::Int> result_form_)
    {
        [[maybe_unused]] const auto out_ = result_out_.field<"whole">();
        // when, line 60 (TIME-3)
        {
            const auto outcome_00_ = ::hgl::demo_hgl::lifting_hgl::m_::attempt_hgl(::hglrt::checked_whole(value_hgl));
            if (result_form_.value() == 1)
            {
                const auto published_01_ = ::hglrt::require_result(outcome_00_, ::std::source_location::current());
                ::hglrt::publish(out_, outcome_00_);
                ::hglrt::publish(result_out_.field<"success">(), published_01_);
            }
            else
            {
                const auto published_02_ = ::hglrt::result_or_null(outcome_00_);
                ::hglrt::publish(out_, outcome_00_);
                ::hglrt::publish(result_out_.field<"nullable">(), published_02_);
            }
            return;
        }
    }
};
}  // namespace n_::returned_hgl
namespace w_
{
// returned(value: i64) -> result<i64, error> (node), module demo.lifting, line 59
::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> returned_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::field_port<0>(::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::returned_hgl::impl_>(wiring_, value_hgl, ::hgraph::Int{0}));
}
}  // namespace w_
namespace w_
{
// returned(value: i64) -> result<i64, error> (node), module demo.lifting, line 59
::hgraph::Port<::hgraph::TS<::hgraph::Int>> returned_hgl_result_value_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::field_port<1>(::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::returned_hgl::impl_>(wiring_, value_hgl, ::hgraph::Int{1}));
}
}  // namespace w_
namespace w_
{
// returned(value: i64) -> result<i64, error> (node), module demo.lifting, line 59
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> returned_hgl_result_nullable_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::field_port<2>(::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::returned_hgl::impl_>(wiring_, value_hgl, ::hgraph::Int{0}));
}
}  // namespace w_

namespace n_::outcome_hgl
{
// outcome(taken: result<i64, error>) -> str (node), module demo.lifting, line 63
struct impl_
{
    static constexpr auto name = "demo.lifting::outcome";

    static void eval([[maybe_unused]] ::hgraph::In<"taken", ::hgraph::TS<::hglrt::result<::hgraph::Int>>> taken_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 64 (TIME-3)
        {
            if ((!(::hglrt::checked_whole(taken_hgl)).has_value()))
            {
                ::hglrt::publish(out_, ((::hglrt::checked_whole(taken_hgl)).error()).message);
                return;
            }
            ::hglrt::publish(out_, ::hgraph::Str{"ok"});
            return;
        }
    }
};
}  // namespace n_::outcome_hgl
namespace w_
{
// outcome(taken: result<i64, error>) -> str (node), module demo.lifting, line 63
::hgraph::Port<::hgraph::TS<::hgraph::Str>> outcome_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> taken_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::outcome_hgl::impl_>(wiring_, taken_hgl);
}
}  // namespace w_

namespace n_::outcomes_hgl
{
// outcomes(value: i64) -> str (graph), module demo.lifting, line 70
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::outcomes", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::returned_hgl(wiring_, value_hgl);
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::outcome_hgl(wiring_, port_00_);
    }
};
}  // namespace n_::outcomes_hgl
namespace w_
{
// outcomes(value: i64) -> str (graph), module demo.lifting, line 70
::hgraph::Port<::hgraph::TS<::hgraph::Str>> outcomes_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::outcomes_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::shifted_hgl
{
// shifted(value: i64, const by: i64) -> i64 (node), module demo.lifting, line 75
struct impl_
{
    static constexpr auto name = "demo.lifting::shifted";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Int> by_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 76 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::add__i64_i64(::hglrt::require_result(::hgl::demo_hgl::lifting_hgl::m_::attempt_hgl(::hglrt::checked_whole(value_hgl)), ::std::source_location::current()), by_hgl.value()));
            return;
        }
    }
};
}  // namespace n_::shifted_hgl
namespace w_
{
// shifted(value: i64, const by: i64) -> i64 (node), module demo.lifting, line 75
::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Int by_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::shifted_hgl::impl_>(wiring_, value_hgl, by_hgl);
}
}  // namespace w_

namespace n_::shifted_values_hgl
{
// shifted_values(value: i64) -> i64 (graph), module demo.lifting, line 79
struct impl_
{
    // The `capture` of `shifted` on line 80 (ERR-7): the graph the
    // library's boundary evaluates as its child.
    struct captured_02_
    {
        static constexpr auto name = "demo.lifting:capture(shifted)";
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_, [[maybe_unused]] ::hgraph::Scalar<"by", ::hgraph::Int> input_01_)
        {
            return ::hgl::demo_hgl::lifting_hgl::m_::w_::shifted_hgl(wiring_, input_00_, input_01_.value());
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::shifted_values", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const auto boundary_hgl = ::hglrt::capture<captured_02_>(wiring_, value_hgl, static_cast<::hgraph::Int>(5));
        return ::hglrt::captured_value(boundary_hgl);
    }
};
}  // namespace n_::shifted_values_hgl
namespace w_
{
// shifted_values(value: i64) -> i64 (graph), module demo.lifting, line 79
::hgraph::Port<::hgraph::TS<::hgraph::Int>> shifted_values_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::shifted_values_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::guarded_hgl
{
// guarded(value: i64) -> i64 (graph), module demo.lifting, line 84
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::guarded", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::raised_hgl(wiring_, value_hgl);
    }
};
}  // namespace n_::guarded_hgl
namespace w_
{
// guarded(value: i64) -> i64 (graph), module demo.lifting, line 84
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::guarded_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::guarded_values_hgl
{
// guarded_values(value: i64) -> i64 (graph), module demo.lifting, line 88
struct impl_
{
    // The `capture` of `guarded` on line 89 (ERR-7): the graph the
    // library's boundary evaluates as its child.
    struct captured_01_
    {
        static constexpr auto name = "demo.lifting:capture(guarded)";
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_)
        {
            return ::hgl::demo_hgl::lifting_hgl::m_::w_::guarded_hgl(wiring_, input_00_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::guarded_values", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_02_ = ::hglrt::capture<captured_01_>(wiring_, value_hgl);
        return ::hglrt::captured_value(port_02_);
    }
};
}  // namespace n_::guarded_values_hgl
namespace w_
{
// guarded_values(value: i64) -> i64 (graph), module demo.lifting, line 88
::hgraph::Port<::hgraph::TS<::hgraph::Int>> guarded_values_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::guarded_values_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::write_then_fail_hgl
{
// write_then_fail(value: i64) -> i64 (node), module demo.lifting, line 94
struct impl_
{
    static constexpr auto name = "demo.lifting::write_then_fail";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        ::hglrt::WholeEvaluation<decltype(out_)> whole_evaluation_{out_};
        whole_evaluation_.run([&](auto& out_) {
            // when, line 96 (TIME-3)
            {
                ::hglrt::publish(out_, ::hglrt::checked_whole(value_hgl));
                [[maybe_unused]] const ::hgraph::Int tenfold_hgl = ::hglrt::require_result(::hgl::demo_hgl::lifting_hgl::m_::attempt_hgl(::hglrt::checked_whole(value_hgl)), ::std::source_location::current());
                ::hglrt::publish(out_, tenfold_hgl);
            }
        });
    }
};
}  // namespace n_::write_then_fail_hgl
namespace w_
{
// write_then_fail(value: i64) -> i64 (node), module demo.lifting, line 94
::hgraph::Port<::hgraph::TS<::hgraph::Int>> write_then_fail_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::write_then_fail_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::written_values_hgl
{
// written_values(value: i64) -> i64 (graph), module demo.lifting, line 103
struct impl_
{
    // The `capture` of `write_then_fail` on line 104 (ERR-7): the graph the
    // library's boundary evaluates as its child.
    struct captured_01_
    {
        static constexpr auto name = "demo.lifting:capture(write_then_fail)";
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_)
        {
            return ::hgl::demo_hgl::lifting_hgl::m_::w_::write_then_fail_hgl(wiring_, input_00_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::written_values", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const auto boundary_hgl = ::hglrt::capture<captured_01_>(wiring_, value_hgl);
        return ::hglrt::captured_value(boundary_hgl);
    }
};
}  // namespace n_::written_values_hgl
namespace w_
{
// written_values(value: i64) -> i64 (graph), module demo.lifting, line 103
::hgraph::Port<::hgraph::TS<::hgraph::Int>> written_values_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::written_values_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::raise_again_hgl
{
// raise_again(first: error, repeat: bool) -> error (node), module demo.lifting, line 110
struct impl_
{
    static constexpr auto name = "demo.lifting::raise_again";

    static void eval([[maybe_unused]] ::hgraph::In<"first", ::hgraph::TS<::hglrt::error>> first_hgl, [[maybe_unused]] ::hgraph::In<"repeat", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> repeat_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hglrt::error>> out_)
    {
        // when, line 111 (TIME-3)
        if (::hglrt::fn_modified(first_hgl))
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(first_hgl));
            return;
        }
        // when, line 112 (TIME-3)
        if (::hglrt::fn_modified(repeat_hgl))
        {
            [[maybe_unused]] const ::hglrt::result<::hglrt::error> failure_hgl = ::hglrt::result<::hglrt::error>{::std::unexpect, ::hglrt::checked_whole(first_hgl)};
            ::hglrt::publish(out_, ::hglrt::require_result(failure_hgl, ::std::source_location::current()));
            return;
        }
    }
};
}  // namespace n_::raise_again_hgl
namespace w_
{
// raise_again(first: error, repeat: bool) -> error (node), module demo.lifting, line 110
::hgraph::Port<::hgraph::TS<::hglrt::error>> raise_again_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::error>> first_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::raise_again_hgl::impl_>(wiring_, first_hgl, repeat_hgl);
}
}  // namespace w_

namespace n_::handled_hgl
{
// handled(value: i64, repeat: bool) -> error (graph), module demo.lifting, line 118
struct impl_
{
    // The `capture` of `raised` on line 119 (ERR-7): the graph the
    // library's boundary evaluates as its child.
    struct captured_01_
    {
        static constexpr auto name = "demo.lifting:capture(raised)";
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_)
        {
            return ::hgl::demo_hgl::lifting_hgl::m_::w_::raised_hgl(wiring_, input_00_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hglrt::error>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::handled", call_site_};
        return body_(wiring_, value_hgl, repeat_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hglrt::error>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const auto inner_hgl = ::hglrt::capture<captured_01_>(wiring_, value_hgl);
        const auto port_02_ = ::hglrt::captured_error(inner_hgl);
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::raise_again_hgl(wiring_, port_02_, repeat_hgl);
    }
};
}  // namespace n_::handled_hgl
namespace w_
{
// handled(value: i64, repeat: bool) -> error (graph), module demo.lifting, line 118
::hgraph::Port<::hgraph::TS<::hglrt::error>> handled_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::handled_hgl::impl_::compose(wiring_, value_hgl, repeat_hgl, call_site_);
}
}  // namespace w_

namespace n_::kept_time_hgl
{
// kept_time(first: error, repeated: error) -> datetime (node), module demo.lifting, line 123
struct impl_
{
    static constexpr auto name = "demo.lifting::kept_time";

    static void eval([[maybe_unused]] ::hgraph::In<"first", ::hgraph::TS<::hglrt::error>, ::hgraph::InputActivity::Passive> first_hgl, [[maybe_unused]] ::hgraph::In<"repeated", ::hgraph::TS<::hglrt::error>> repeated_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::DateTime>> out_)
    {
        // when, line 124 (TIME-3)
        if (::hglrt::fn_modified(repeated_hgl))
        {
            [[maybe_unused]] const ::std::optional<::hgraph::ErrorContext> original_hgl = (::hglrt::checked_whole(first_hgl)).context;
            [[maybe_unused]] const ::std::optional<::hgraph::ErrorContext> again_hgl = (::hglrt::checked_whole(repeated_hgl)).context;
            if (((!original_hgl.has_value()) || (!again_hgl.has_value())))
            {
                ::hglrt::publish(out_, ::hgl::core_hgl::m_::never_hgl());
                return;
            }
            if (([&] { const ::hgraph::Str argument_00_ = ((*original_hgl)).node; const ::hgraph::Str argument_01_ = ((*again_hgl)).node; return ::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d121_::of_str_hgl(argument_00_, argument_01_); }() || [&] { const ::hgraph::Str argument_02_ = ((*original_hgl)).phase; const ::hgraph::Str argument_03_ = ((*again_hgl)).phase; return ::hgl::core_hgl::m_::c_::i_::ne_1_1T_1T_1hgl_d121_::of_str_hgl(argument_02_, argument_03_); }()))
            {
                ::hglrt::publish(out_, ::hgl::core_hgl::m_::never_hgl());
                return;
            }
            ::hglrt::publish(out_, ((*again_hgl)).evaluation_time);
            return;
        }
    }
};
}  // namespace n_::kept_time_hgl
namespace w_
{
// kept_time(first: error, repeated: error) -> datetime (node), module demo.lifting, line 123
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> kept_time_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::error>> first_hgl, ::hgraph::Port<::hgraph::TS<::hglrt::error>> repeated_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::kept_time_hgl::impl_>(wiring_, first_hgl, repeated_hgl);
}
}  // namespace w_

namespace n_::provenance_hgl
{
// provenance(value: i64, repeat: bool) -> datetime (graph), module demo.lifting, line 133
struct impl_
{
    // The `capture` of `handled` on line 134 (ERR-7): the graph the
    // library's boundary evaluates as its child.
    struct captured_02_
    {
        static constexpr auto name = "demo.lifting:capture(handled)";
        static ::hgraph::Port<::hgraph::TS<::hglrt::error>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_01_)
        {
            return ::hgl::demo_hgl::lifting_hgl::m_::w_::handled_hgl(wiring_, input_00_, input_01_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::provenance", call_site_};
        return body_(wiring_, value_hgl, repeat_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const auto outer_hgl = ::hglrt::capture<captured_02_>(wiring_, value_hgl, repeat_hgl);
        const auto port_03_ = ::hglrt::captured_value(outer_hgl);
        const auto port_04_ = ::hglrt::captured_error(outer_hgl);
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::kept_time_hgl(wiring_, port_03_, port_04_);
    }
};
}  // namespace n_::provenance_hgl
namespace w_
{
// provenance(value: i64, repeat: bool) -> datetime (graph), module demo.lifting, line 133
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> provenance_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> repeat_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::provenance_hgl::impl_::compose(wiring_, value_hgl, repeat_hgl, call_site_);
}
}  // namespace w_

namespace n_::errors_of_hgl
{
// errors_of(value: i64) -> error (graph), module demo.lifting, line 179
struct impl_
{
    // The `capture` of `raised` on line 180 (ERR-7): the graph the
    // library's boundary evaluates as its child.
    struct captured_01_
    {
        static constexpr auto name = "demo.lifting:capture(raised)";
        static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_)
        {
            return ::hgl::demo_hgl::lifting_hgl::m_::w_::raised_hgl(wiring_, input_00_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hglrt::error>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::errors_of", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hglrt::error>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const auto boundary_hgl = ::hglrt::capture<captured_01_>(wiring_, value_hgl);
        return ::hglrt::captured_error(boundary_hgl);
    }
};
}  // namespace n_::errors_of_hgl
namespace w_
{
// errors_of(value: i64) -> error (graph), module demo.lifting, line 179
::hgraph::Port<::hgraph::TS<::hglrt::error>> errors_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::errors_of_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::message_of_hgl
{
// message_of(value: i64) -> str (graph), module demo.lifting, line 193
struct impl_
{
    struct read_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:read:194";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::hglrt::error>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
        {
            ::hglrt::publish(out_, (::hglrt::checked_whole(input_)).message);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::message_of", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::errors_of_hgl(wiring_, value_hgl);
        return ::hglrt::shared_node<read_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::message_of_hgl
namespace w_
{
// message_of(value: i64) -> str (graph), module demo.lifting, line 193
::hgraph::Port<::hgraph::TS<::hgraph::Str>> message_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::message_of_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::code_of_hgl
{
// code_of(value: i64) -> str? (graph), module demo.lifting, line 197
struct impl_
{
    struct read_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:read:198";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::hglrt::error>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> out_)
        {
            ::hglrt::publish(out_, (::hglrt::checked_whole(input_)).code);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::code_of", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::errors_of_hgl(wiring_, value_hgl);
        return ::hglrt::shared_node<read_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::code_of_hgl
namespace w_
{
// code_of(value: i64) -> str? (graph), module demo.lifting, line 197
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Str>>> code_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::code_of_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::phase_of_hgl
{
// phase_of(value: i64) -> str (graph), module demo.lifting, line 201
struct impl_
{
    struct read_01_
    {
        static constexpr auto name = "demo.lifting:read:202";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::hglrt::error>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
        {
            ::hglrt::publish(out_, (::hglrt::require_non_null<::hgraph::ErrorContext>((::hglrt::checked_whole(input_)).context, ::std::source_location::current())).phase);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::phase_of", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::errors_of_hgl(wiring_, value_hgl);
        return ::hgraph::wire<read_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::phase_of_hgl
namespace w_
{
// phase_of(value: i64) -> str (graph), module demo.lifting, line 201
::hgraph::Port<::hgraph::TS<::hgraph::Str>> phase_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::phase_of_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::node_of_hgl
{
// node_of(value: i64) -> str (graph), module demo.lifting, line 205
struct impl_
{
    struct read_01_
    {
        static constexpr auto name = "demo.lifting:read:206";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::hglrt::error>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
        {
            ::hglrt::publish(out_, (::hglrt::require_non_null<::hgraph::ErrorContext>((::hglrt::checked_whole(input_)).context, ::std::source_location::current())).node);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::node_of", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::errors_of_hgl(wiring_, value_hgl);
        return ::hgraph::wire<read_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::node_of_hgl
namespace w_
{
// node_of(value: i64) -> str (graph), module demo.lifting, line 205
::hgraph::Port<::hgraph::TS<::hgraph::Str>> node_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::node_of_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::timed_of_hgl
{
// timed_of(value: i64) -> datetime (graph), module demo.lifting, line 209
struct impl_
{
    struct read_01_
    {
        static constexpr auto name = "demo.lifting:read:210";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::hglrt::error>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::DateTime>> out_)
        {
            ::hglrt::publish(out_, (::hglrt::require_non_null<::hgraph::ErrorContext>((::hglrt::checked_whole(input_)).context, ::std::source_location::current())).evaluation_time);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::timed_of", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::errors_of_hgl(wiring_, value_hgl);
        return ::hgraph::wire<read_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::timed_of_hgl
namespace w_
{
// timed_of(value: i64) -> datetime (graph), module demo.lifting, line 209
::hgraph::Port<::hgraph::TS<::hgraph::DateTime>> timed_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::timed_of_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::constructed_hgl
{
// constructed(value: i64) -> error (node), module demo.lifting, line 213
struct impl_
{
    static constexpr auto name = "demo.lifting::constructed";

    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hglrt::error>> out_)
    {
        // when, line 214 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::make_error(::hgraph::Str{"constructed"}, ::hgraph::Str{"made.up"}));
            return;
        }
    }
};
}  // namespace n_::constructed_hgl
namespace w_
{
// constructed(value: i64) -> error (node), module demo.lifting, line 213
::hgraph::Port<::hgraph::TS<::hglrt::error>> constructed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::constructed_hgl::impl_>(wiring_, value_hgl);
}
}  // namespace w_

namespace n_::phase_of_constructed_hgl
{
// phase_of_constructed(value: i64) -> str (graph), module demo.lifting, line 217
struct impl_
{
    struct read_01_
    {
        static constexpr auto name = "demo.lifting:read:218";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::hglrt::error>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
        {
            ::hglrt::publish(out_, (::hglrt::require_non_null<::hgraph::ErrorContext>((::hglrt::checked_whole(input_)).context, ::std::source_location::current())).phase);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::phase_of_constructed", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::constructed_hgl(wiring_, value_hgl);
        return ::hgraph::wire<read_01_>(wiring_, port_00_);
    }
};
}  // namespace n_::phase_of_constructed_hgl
namespace w_
{
// phase_of_constructed(value: i64) -> str (graph), module demo.lifting, line 217
::hgraph::Port<::hgraph::TS<::hgraph::Str>> phase_of_constructed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::phase_of_constructed_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

// or_zero(a: i64, b: i64?) -> i64 (`const fn`), module demo.lifting, line 233
::hgraph::Int or_zero_hgl([[maybe_unused]] ::hgraph::Int a_hgl, [[maybe_unused]] ::std::optional<::hgraph::Int> b_hgl)
{
    [[maybe_unused]] const ::std::optional<::hgraph::Int> x_hgl = b_hgl;
    if ((!x_hgl.has_value()))
    {
        return a_hgl;
    }
    return ::hglrt::add__i64_i64(a_hgl, (*x_hgl));
}

namespace n_::or_zero_of_hgl
{
// or_zero_of(a: i64, b: i64) -> i64 (graph), module demo.lifting, line 239
struct impl_
{
    // The call of `or_zero` on line 239, lifted (FN-6).
    struct lifted_01_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:or_zero";
        static void eval([[maybe_unused]] ::hgraph::In<"a", ::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::In<"b", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> input_00_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
        {
            [[maybe_unused]] const ::std::optional<::hgraph::Int> b_hgl = ::hglrt::fn_valid(input_00_) ? ::std::optional<::hgraph::Int>{::hglrt::checked_whole(input_00_)} : ::std::optional<::hgraph::Int>{::std::nullopt};
            ::hglrt::publish(out_, ::hgl::demo_hgl::lifting_hgl::m_::or_zero_hgl(::hglrt::checked_whole(a_hgl), b_hgl));
            return;
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::or_zero_of", call_site_};
        return body_(wiring_, a_hgl, b_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Int>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<lifted_01_>(wiring_, a_hgl, b_hgl);
    }
};
}  // namespace n_::or_zero_of_hgl
namespace w_
{
// or_zero_of(a: i64, b: i64) -> i64 (graph), module demo.lifting, line 239
::hgraph::Port<::hgraph::TS<::hgraph::Int>> or_zero_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> a_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> b_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::or_zero_of_hgl::impl_::compose(wiring_, a_hgl, b_hgl, call_site_);
}
}  // namespace w_

namespace n_::shown_hgl
{
// shown(x: i64?) -> str (node), module demo.lifting, line 241
struct impl_
{
    static constexpr auto name = "demo.lifting::shown";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> x_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Str>> out_)
    {
        // when, line 242 (TIME-3)
        {
            [[maybe_unused]] const ::std::optional<::hgraph::Int> v_hgl = ::hglrt::checked_whole(x_hgl);
            if ((!v_hgl.has_value()))
            {
                ::hglrt::publish(out_, ::hgraph::Str{"null"});
                return;
            }
            ::hglrt::publish(out_, ::hglrt::convert_i64<::hgraph::Str>((*v_hgl)));
            return;
        }
    }
};
}  // namespace n_::shown_hgl
namespace w_
{
// shown(x: i64?) -> str (node), module demo.lifting, line 241
::hgraph::Port<::hgraph::TS<::hgraph::Str>> shown_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> x_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::shown_hgl::impl_>(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::relayed_hgl
{
// relayed(x: i64) -> i64 (node), module demo.lifting, line 249
struct impl_
{
    static constexpr auto name = "demo.lifting::relayed";

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // when, line 250 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::checked_whole(x_hgl));
            return;
        }
    }
};
}  // namespace n_::relayed_hgl
namespace w_
{
// relayed(x: i64) -> i64 (node), module demo.lifting, line 249
::hgraph::Port<::hgraph::TS<::hgraph::Int>> relayed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::relayed_hgl::impl_>(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::shown_of_hgl
{
// shown_of(x: i64) -> str (graph), module demo.lifting, line 253
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::shown_of", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::relayed_hgl(wiring_, x_hgl);
        const auto port_01_ = (port_00_).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::shown_hgl(wiring_, port_01_);
    }
};
}  // namespace n_::shown_of_hgl
namespace w_
{
// shown_of(x: i64) -> str (graph), module demo.lifting, line 253
::hgraph::Port<::hgraph::TS<::hgraph::Str>> shown_of_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::shown_of_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::shown_five_hgl
{
// shown_five(flag: bool) -> str (graph), module demo.lifting, line 255
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::shown_five", call_site_};
        return body_(wiring_, flag_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hglrt::constant<::hgraph::Int>(wiring_, 5);
        const auto port_01_ = (port_00_).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::shown_hgl(wiring_, port_01_);
    }
};
}  // namespace n_::shown_five_hgl
namespace w_
{
// shown_five(flag: bool) -> str (graph), module demo.lifting, line 255
::hgraph::Port<::hgraph::TS<::hgraph::Str>> shown_five_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::shown_five_hgl::impl_::compose(wiring_, flag_hgl, call_site_);
}
}  // namespace w_

namespace n_::widened_result_hgl
{
// widened_result(x: i64) -> i64? (graph), module demo.lifting, line 257
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::widened_result", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return (x_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
    }
};
}  // namespace n_::widened_result_hgl
namespace w_
{
// widened_result(x: i64) -> i64? (graph), module demo.lifting, line 257
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> widened_result_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::widened_result_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::widened_node_result_hgl
{
// widened_node_result(x: i64) -> i64? (graph), module demo.lifting, line 259
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::widened_node_result", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        [[maybe_unused]] const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl = ::hgl::demo_hgl::lifting_hgl::m_::w_::relayed_hgl(wiring_, x_hgl);
        return (y_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
    }
};
}  // namespace n_::widened_node_result_hgl
namespace w_
{
// widened_node_result(x: i64) -> i64? (graph), module demo.lifting, line 259
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> widened_node_result_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::widened_node_result_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::produced_hgl
{
// produced(command: i64) -> i64 (node), module demo.lifting, line 264
struct impl_
{
    static constexpr auto name = "demo.lifting::produced";

    static void eval([[maybe_unused]] ::hgraph::In<"command", ::hgraph::TS<::hgraph::Int>> command_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        // TIME-7, END-4: a write that would make `out` valid again fails.
        ::hglrt::Invalidation invalidated_;
        // when, line 266 (TIME-3)
        {
            if (::hgl::core_hgl::m_::c_::ne_1_1f64_1f64_1i64_1i64_1hgl_d123_(0.0, 0.0, ::hglrt::checked_whole(command_hgl), 0))
            {
                ::hglrt::publish(out_, invalidated_.admit(out_, ::hglrt::checked_whole(command_hgl)));
                return;
            }
            (invalidated_.mark(), ::hglrt::fn_invalidate(out_));
        }
    }
};
}  // namespace n_::produced_hgl
namespace w_
{
// produced(command: i64) -> i64 (node), module demo.lifting, line 264
::hgraph::Port<::hgraph::TS<::hgraph::Int>> produced_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::produced_hgl::impl_>(wiring_, command_hgl);
}
}  // namespace w_

namespace n_::validity_hgl
{
// validity(x: i64?) -> bool (node), module demo.lifting, line 272
struct impl_
{
    static constexpr auto name = "demo.lifting::validity";

    // The node's `state` and `cache` (TIME-6).
    struct state_type_
    {
        // The cycle the node started in (CTRL-2).
        ::hgraph::DateTime start_time_{};
        // TIME-3, END-4: what is kept of each input as an evaluation ends.
        ::hglrt::InputRecord input_valid_0_{};
    };

    static void start([[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::DateTime start_now_)
    {
        state_.set(state_type_{});
        state_.modify().start_time_ = start_now_;
    }

    static void eval([[maybe_unused]] ::hgraph::In<"x", ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> x_hgl, [[maybe_unused]] ::hgraph::State<state_type_> state_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
    {
        [[maybe_unused]] const ::hglrt::LossWatch input_loss_0_{x_hgl, state_.modify().input_valid_0_, state_.ref().start_time_};
        if (!((::hglrt::fn_is_active(x_hgl) && ::hglrt::ticked(x_hgl, input_loss_0_)))) return;
        // when, line 273 (TIME-3)
        {
            ::hglrt::publish(out_, ::hglrt::fn_valid(x_hgl));
            return;
        }
    }
};
}  // namespace n_::validity_hgl
}  // namespace hgl::demo_hgl::lifting_hgl::m_

// The state of the node, as hgraph holds it (TIME-6).
template <>
struct hgraph::scalar_descriptor<::hgl::demo_hgl::lifting_hgl::m_::n_::validity_hgl::impl_::state_type_>
{
    [[nodiscard]] static constexpr bool is_concrete() noexcept { return true; }
    [[nodiscard]] static const ValueTypeMetaData* value_meta()
    {
        return TypeRegistry::instance().register_scalar<::hgl::demo_hgl::lifting_hgl::m_::n_::validity_hgl::impl_::state_type_>("hgl:demo.lifting::validity.state");
    }
};

namespace hgl::demo_hgl::lifting_hgl::m_
{
namespace w_
{
// validity(x: i64?) -> bool (node), module demo.lifting, line 272
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> x_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::validity_hgl::impl_>(wiring_, x_hgl);
}
}  // namespace w_

namespace n_::widened_validity_hgl
{
// widened_validity(command: i64) -> bool (graph), module demo.lifting, line 276
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::widened_validity", call_site_};
        return body_(wiring_, command_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::produced_hgl(wiring_, command_hgl);
        const auto port_01_ = (port_00_).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::validity_hgl(wiring_, port_01_);
    }
};
}  // namespace n_::widened_validity_hgl
namespace w_
{
// widened_validity(command: i64) -> bool (graph), module demo.lifting, line 276
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> widened_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::widened_validity_hgl::impl_::compose(wiring_, command_hgl, call_site_);
}
}  // namespace w_

namespace n_::branch_widened_hgl
{
// branch_widened(flag: bool, x: i64, y: i64) -> i64? (graph), module demo.lifting, line 278
struct impl_
{
    // The `if` on line 279 over a connection (CTRL-2, CTRL-13 to CTRL-15): a child
    // graph for each branch, of which hgraph's `switch_` runs the one selected.
    struct switch_00_
    {
        // The branch selected while the condition is `true`.
        struct branch_00_
        {
            static constexpr auto name = "demo.lifting:if on line 279";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hglrt::selected_child_result(wiring_, (x_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>()));
            }
        };

        // The branch selected while the condition is `false`.
        struct branch_01_
        {
            static constexpr auto name = "demo.lifting:if on line 279";
            static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> compose([[maybe_unused]] ::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl)
            {
                return ::hglrt::branch_result(wiring_, ::hglrt::selected_child_result(wiring_, (y_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>()));
            }
        };

        static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> wire_(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> key_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl)
        {
            const ::std::array<::hgraph::WiringPortRef, 2> inputs_{x_hgl.erased(), y_hgl.erased()};
            const auto shaped_ = ::hglrt::branch_inputs(inputs_);
            ::std::vector<::hgraph::SwitchBranchGraph> branches_;
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(true)}, ::hglrt::compile_branch<branch_00_>(wiring_, shaped_)});
            branches_.push_back(::hgraph::SwitchBranchGraph{::hgraph::Value{static_cast<::hgraph::Bool>(false)}, ::hglrt::compile_branch<branch_01_>(wiring_, shaped_)});
            const auto selected_ = ::hgraph::Port<void>{wiring_, ::hglrt::if_<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>(wiring_, key_.erased(), shaped_.sources, ::std::move(branches_))}.as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
            return ::hglrt::selected_result(wiring_, key_, selected_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::branch_widened", call_site_};
        return body_(wiring_, flag_hgl, x_hgl, y_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return switch_00_::wire_(wiring_, flag_hgl, x_hgl, y_hgl);
    }
};
}  // namespace n_::branch_widened_hgl
namespace w_
{
// branch_widened(flag: bool, x: i64, y: i64) -> i64? (graph), module demo.lifting, line 278
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> branch_widened_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> y_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::branch_widened_hgl::impl_::compose(wiring_, flag_hgl, x_hgl, y_hgl, call_site_);
}
}  // namespace w_

namespace n_::captured_shown_hgl
{
// captured_shown(x: i64) -> str (graph), module demo.lifting, line 283
struct impl_
{
    // The `capture` of `shown` on line 284 (ERR-7): the graph the
    // library's boundary evaluates as its child.
    struct captured_02_
    {
        static constexpr auto name = "demo.lifting:capture(shown)";
        static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> input_00_)
        {
            return ::hgl::demo_hgl::lifting_hgl::m_::w_::shown_hgl(wiring_, input_00_);
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::captured_shown", call_site_};
        return body_(wiring_, x_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_01_ = (x_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
        [[maybe_unused]] const auto boundary_hgl = ::hglrt::capture<captured_02_>(wiring_, port_01_);
        return ::hglrt::captured_value(boundary_hgl);
    }
};
}  // namespace n_::captured_shown_hgl
namespace w_
{
// captured_shown(x: i64) -> str (graph), module demo.lifting, line 283
::hgraph::Port<::hgraph::TS<::hgraph::Str>> captured_shown_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> x_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::captured_shown_hgl::impl_::compose(wiring_, x_hgl, call_site_);
}
}  // namespace w_

namespace n_::pick_hgl
{
// pick(flag: bool, ref low: i64?) -> ref i64? (node), module demo.lifting, line 291
struct impl_
{
    static constexpr auto name = "demo.lifting::pick";

    static void eval([[maybe_unused]] ::hgraph::In<"flag", ::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::In<"low", ::hgraph::REF<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> low_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::REF<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>> out_)
    {
        // when, line 292 (TIME-3)
        if (::hglrt::fn_modified(flag_hgl))
        {
            out_.set(::hglrt::designation(low_hgl));
            return;
        }
    }
};
}  // namespace n_::pick_hgl
namespace w_
{
// pick(flag: bool, ref low: i64?) -> ref i64? (node), module demo.lifting, line 291
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> pick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> low_hgl)
{
    return ::hglrt::shared_node<::hgl::demo_hgl::lifting_hgl::m_::n_::pick_hgl::impl_>(wiring_, flag_hgl, ::hglrt::designated(wiring_, low_hgl)).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
}
}  // namespace w_

namespace n_::picked_hgl
{
// picked(flag: bool, low: i64) -> i64? (graph), module demo.lifting, line 295
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::picked", call_site_};
        return body_(wiring_, flag_hgl, low_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = (low_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::pick_hgl(wiring_, flag_hgl, port_00_);
    }
};
}  // namespace n_::picked_hgl
namespace w_
{
// picked(flag: bool, low: i64) -> i64? (graph), module demo.lifting, line 295
::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> picked_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::picked_hgl::impl_::compose(wiring_, flag_hgl, low_hgl, call_site_);
}
}  // namespace w_

namespace n_::picked_validity_hgl
{
// picked_validity(flag: bool, command: i64) -> bool (graph), module demo.lifting, line 297
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::picked_validity", call_site_};
        return body_(wiring_, flag_hgl, command_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_00_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::produced_hgl(wiring_, command_hgl);
        const auto port_01_ = (port_00_).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
        const auto port_02_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::pick_hgl(wiring_, flag_hgl, port_01_);
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::validity_hgl(wiring_, port_02_);
    }
};
}  // namespace n_::picked_validity_hgl
namespace w_
{
// picked_validity(flag: bool, command: i64) -> bool (graph), module demo.lifting, line 297
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> picked_validity_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> command_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::picked_validity_hgl::impl_::compose(wiring_, flag_hgl, command_hgl, call_site_);
}
}  // namespace w_

namespace n_::captured_pick_hgl
{
// captured_pick(flag: bool, low: i64) -> str (graph), module demo.lifting, line 299
struct impl_
{
    // The `capture` of `pick` on line 299 (ERR-7): the graph the
    // library's boundary evaluates as its child.
    struct captured_03_
    {
        static constexpr auto name = "demo.lifting:capture(pick)";
        static constexpr bool returns_designation = true;
        static ::hgraph::Port<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_00_, [[maybe_unused]] ::hgraph::Port<::hgraph::REF<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>> input_01_)
        {
            return ::hglrt::designating<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>(wiring_, ::hgl::demo_hgl::lifting_hgl::m_::w_::pick_hgl(wiring_, input_00_, input_01_.as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>()));
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::captured_pick", call_site_};
        return body_(wiring_, flag_hgl, low_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Str>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        const auto port_02_ = (low_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();
        const auto port_04_ = ::hglrt::capture<captured_03_>(wiring_, flag_hgl, port_02_);
        const auto port_05_ = ::hglrt::captured_value(port_04_);
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::shown_hgl(wiring_, port_05_);
    }
};
}  // namespace n_::captured_pick_hgl
namespace w_
{
// captured_pick(flag: bool, low: i64) -> str (graph), module demo.lifting, line 299
::hgraph::Port<::hgraph::TS<::hgraph::Str>> captured_pick_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> flag_hgl, ::hgraph::Port<::hgraph::TS<::hgraph::Int>> low_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::captured_pick_hgl::impl_::compose(wiring_, flag_hgl, low_hgl, call_site_);
}
}  // namespace w_

namespace n_::failed_hgl
{
// failed(value: result<i64, error>) -> bool (graph), module demo.lifting, line 323
struct impl_
{
    struct read_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:read:323";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::hglrt::result<::hgraph::Int>>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, (!(::hglrt::checked_whole(input_)).has_value()));
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::failed", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<read_00_>(wiring_, value_hgl);
    }
};
}  // namespace n_::failed_hgl
namespace w_
{
// failed(value: result<i64, error>) -> bool (graph), module demo.lifting, line 323
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> failed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::failed_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::passed_hgl
{
// passed(value: result<i64, error>) -> bool (graph), module demo.lifting, line 325
struct impl_
{
    struct read_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:read:325";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::hglrt::result<::hgraph::Int>>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, (::hglrt::checked_whole(input_)).has_value());
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::passed", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<read_00_>(wiring_, value_hgl);
    }
};
}  // namespace n_::passed_hgl
namespace w_
{
// passed(value: result<i64, error>) -> bool (graph), module demo.lifting, line 325
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> passed_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::passed_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::passed_text_hgl
{
// passed_text(value: result<i64?, str>) -> bool (graph), module demo.lifting, line 327
struct impl_
{
    struct read_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:read:327";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, (::hglrt::checked_whole(input_)).has_value());
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::passed_text", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<read_00_>(wiring_, value_hgl);
    }
};
}  // namespace n_::passed_text_hgl
namespace w_
{
// passed_text(value: result<i64?, str>) -> bool (graph), module demo.lifting, line 327
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> passed_text_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::passed_text_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::failed_text_hgl
{
// failed_text(value: result<str, str>) -> bool (graph), module demo.lifting, line 331
struct impl_
{
    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::failed_text", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hgl::demo_hgl::lifting_hgl::m_::w_::i_::tagged_hgl::of_str_hgl(wiring_, value_hgl);
    }
};
}  // namespace n_::failed_text_hgl
namespace w_
{
// failed_text(value: result<str, str>) -> bool (graph), module demo.lifting, line 331
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> failed_text_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::failed_text_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_

namespace n_::i_::tagged_hgl::of_str_hgl
{
// tagged(value: result<str, str>) -> bool (graph), the instance `str`, module demo.lifting, line 329
struct impl_
{
    struct read_00_
    {
        static constexpr auto specialization = "<selection>";
        static constexpr auto name = "demo.lifting:read:329";
        static void eval(::hgraph::In<"value", ::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> input_, ::hgraph::Out<::hgraph::TS<::hgraph::Bool>> out_)
        {
            ::hglrt::publish(out_, (!(::hglrt::checked_whole(input_)).has_value()));
        }
    };

    static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_ = ::std::source_location::current())
    {
        const ::hglrt::ComposedGraph composed_{"demo.lifting::tagged", call_site_};
        return body_(wiring_, value_hgl, call_site_);
    }

    [[gnu::noinline]] static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> body_(::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::Port<::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_)
    {
        ::hglrt::check_graph_body(call_site_);
        return ::hglrt::shared_node<read_00_>(wiring_, value_hgl);
    }
};
}  // namespace n_::i_::tagged_hgl::of_str_hgl
namespace w_::i_::tagged_hgl
{
// tagged(value: result<str, str>) -> bool (graph), the instance `str`, module demo.lifting, line 329
::hgraph::Port<::hgraph::TS<::hgraph::Bool>> of_str_hgl(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> value_hgl, ::std::source_location call_site_)
{
    return ::hgl::demo_hgl::lifting_hgl::m_::n_::i_::tagged_hgl::of_str_hgl::impl_::compose(wiring_, value_hgl, call_site_);
}
}  // namespace w_::i_::tagged_hgl

}  // namespace hgl::demo_hgl::lifting_hgl::m_

namespace hgl::demo_hgl::lifting_hgl::m_::t_
{

// The call of `scaled` on line 140, lifted (FN-6).
struct lifted_00_4024_
{
    static constexpr auto specialization = "<selection>";
    static constexpr auto name = "demo.lifting:scaled";
    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::In<"factor", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> input_015_, [[maybe_unused]] ::hgraph::In<"offset", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputValidity::Unchecked> input_016_, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        [[maybe_unused]] const ::hgraph::Int factor_hgl = ::hglrt::fn_valid(input_015_) ? ::hgraph::Int{::hglrt::checked_whole(input_015_)} : ::hgraph::Int{2};
        [[maybe_unused]] const ::hgraph::Int offset_hgl = ::hglrt::fn_valid(input_016_) ? ::hgraph::Int{::hglrt::checked_whole(input_016_)} : ::hgraph::Int{0};
        ::hglrt::publish(out_, ::hgl::demo_hgl::lifting_hgl::m_::scaled_hgl(::hglrt::checked_whole(value_hgl), factor_hgl, offset_hgl));
        return;
    }
};

// The call of `scaled` on line 141, lifted (FN-6).
struct lifted_00_4101_
{
    static constexpr auto specialization = "<selection>";
    static constexpr auto name = "demo.lifting:scaled";
    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl, [[maybe_unused]] ::hgraph::Scalar<"offset", ::hgraph::Int> offset_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        ::hglrt::publish(out_, ::hgl::demo_hgl::lifting_hgl::m_::scaled_hgl(::hglrt::checked_whole(value_hgl), factor_hgl.value(), offset_hgl.value()));
        return;
    }
};

void a_default_binds_until_its_input_publishes_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, 3};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 4, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::scaled_by_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 4, 12};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_018_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_09_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        const auto trace_011_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 3};
        const auto trace_013_ = ::hglrt::testing::Dense<::hgraph::Int>{1};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_09_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_011_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_014_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_013_, start_));
        const auto port_017_ = ::hglrt::shared_node<lifted_00_4024_>(wiring_, input_010_, input_012_, input_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_017_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_019_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 7};
        ::hglrt::testing::expect_same(left_018_, right_019_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_022_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_020_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_021_ = ::hglrt::shared_node<lifted_00_4101_>(wiring_, input_020_, static_cast<::hgraph::Int>(2), static_cast<::hgraph::Int>(0));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_021_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_023_ = ::hglrt::testing::Dense<::hgraph::Int>{2, 4};
        ::hglrt::testing::expect_same(left_022_, right_023_);
    }();
}

// The call of `multiplied` on line 146, lifted (FN-6).
struct lifted_00_4218_
{
    static constexpr auto specialization = "<selection>";
    static constexpr auto name = "demo.lifting:multiplied";
    static void eval([[maybe_unused]] ::hgraph::In<"value", ::hgraph::TS<::hgraph::Int>> value_hgl, [[maybe_unused]] ::hgraph::Scalar<"factor", ::hgraph::Int> factor_hgl, [[maybe_unused]] ::hgraph::Out<::hgraph::TS<::hgraph::Int>> out_)
    {
        ::hglrt::publish(out_, ::hgl::demo_hgl::lifting_hgl::m_::multiplied_hgl(::hglrt::checked_whole(value_hgl), factor_hgl.value()));
        return;
    }
};

void an_evals_configuration_is_evaluated_once_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] ::hgraph::Int count_hgl = 0;
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        const ::hgraph::Int argument_02_ = [&]() -> ::hgraph::Int {
    count_hgl = ::hglrt::add__i64_i64(count_hgl, 1);
    return ::hglrt::add__i64_i64(count_hgl, 2);
}();
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const auto port_03_ = ::hglrt::shared_node<lifted_00_4218_>(wiring_, input_01_, static_cast<::hgraph::Int>(argument_02_));
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgraph::Int>{3, 6};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::check(::hglrt::eq__i64_i64_f64_f64(count_hgl, 1, 0.0, 0.0));
}

void a_sink_fails_and_a_capture_of_it_publishes_the_error_hgl()
{
    ::hglrt::testing::statement();
    static_cast<void>(::hglrt::testing::run([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        ::hgl::demo_hgl::lifting_hgl::m_::w_::checked_hgl(wiring_, input_00_);
    }));
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.division_by_zero", [&] {
        static_cast<void>(::hglrt::testing::run([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 0}, start_));
        ::hgl::demo_hgl::lifting_hgl::m_::w_::checked_hgl(wiring_, input_01_);
    }));
    });
    ::hglrt::testing::statement();
    [&] {
        const auto left_04_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_02_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 0, 2}, start_));
        const auto port_03_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::checked_errors_hgl(wiring_, input_02_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_03_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_05_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"clear"}, ::hgraph::Str{"numeric.division_by_zero"}, ::hgraph::Str{"retained"}};
        ::hglrt::testing::expect_same(left_04_, right_05_);
    }();
}

void a_failure_and_a_returned_error_are_told_apart_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1)}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::outcomes_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"ok"}, ::hgraph::Str{"negative input"}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("numeric.out_of_range", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1)}, start_));
        const auto port_05_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::raised_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
}

void a_capture_keeps_the_child_live_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1), 2}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::shifted_values_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{15, ::std::nullopt, 25};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1), 2}, start_));
        const auto port_05_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::guarded_values_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::std::nullopt, 20};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void an_earlier_write_stands_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(2), 3}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::written_values_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Int>{10, ::hglrt::neg__i64(2), 30};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
}

void results_and_errors_are_traces_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hglrt::result<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1)}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::returned_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1result_1i64_1_1error_1_1hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hglrt::result<::hgraph::Int>>{::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{10}}, ::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{::std::unexpect, ::hglrt::make_error(::hgraph::Str{"negative input"}, ::hgraph::Str{"numeric.out_of_range"})}}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hglrt::error>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1)}, start_));
        const auto port_05_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::errors_of_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_error_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hglrt::error>{::std::nullopt, ::hglrt::error{::hglrt::make_error(::hgraph::Str{"negative input"}, ::hgraph::Str{"numeric.out_of_range"})}};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
}

void direct_error_properties_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1)}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::message_of_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Str>{::std::nullopt, ::hgraph::Str{"negative input"}};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_08_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::Str>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1)}, start_));
        const auto port_05_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::code_of_hgl(wiring_, input_04_);
        struct held_06_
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
        const auto result_07_ = port_05_;
        ::hgraph::wire<held_06_>(wiring_, result_07_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1str_1_1hgl(wiring_, result_07_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_09_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Str>>{::std::nullopt, ::std::optional<::hgraph::Str>{::hgraph::Str{"numeric.out_of_range"}}};
        ::hglrt::testing::expect_same(left_08_, right_09_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_012_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_010_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, ::hglrt::neg__i64(1)}, start_));
        const auto port_011_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::phase_of_hgl(wiring_, input_010_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_011_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_013_ = ::hglrt::testing::Dense<::hgraph::Str>{::std::nullopt, ::hgraph::Str{"evaluate"}};
        ::hglrt::testing::expect_same(left_012_, right_013_);
    }();
    ::hglrt::testing::statement();
    ::hglrt::testing::raises("value.null", [&] {
        static_cast<void>(::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_014_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1}, start_));
        const auto port_015_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::phase_of_constructed_hgl(wiring_, input_014_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_015_, ::hgraph::Str{::hglrt::testing::run_output});
    }));
    });
}

void a_connection_of_i64_is_one_of_i64_nullable_hgl()
{
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::Int>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt, 2};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Int>{::std::nullopt, 10, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::or_zero_of_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_i64_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 11, 12};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_011_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_09_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_010_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::shown_of_hgl(wiring_, input_09_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_010_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_012_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"1"}, ::hgraph::Str{"2"}};
        ::hglrt::testing::expect_same(left_011_, right_012_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_015_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_013_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Bool>{true}, start_));
        const auto port_014_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::shown_five_hgl(wiring_, input_013_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_014_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_016_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"5"}};
        ::hglrt::testing::expect_same(left_015_, right_016_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_021_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_017_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_018_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::widened_result_hgl(wiring_, input_017_);
        struct held_019_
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
        const auto result_020_ = port_018_;
        ::hgraph::wire<held_019_>(wiring_, result_020_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1i64_1_1hgl(wiring_, result_020_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_022_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{1}, ::std::optional<::hgraph::Int>{2}};
        ::hglrt::testing::expect_same(left_021_, right_022_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_027_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_023_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 2}, start_));
        const auto port_024_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::widened_node_result_hgl(wiring_, input_023_);
        struct held_025_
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
        const auto result_026_ = port_024_;
        ::hgraph::wire<held_025_>(wiring_, result_026_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1i64_1_1hgl(wiring_, result_026_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_028_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{1}, ::std::optional<::hgraph::Int>{2}};
        ::hglrt::testing::expect_same(left_027_, right_028_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_031_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_029_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{1, 0, 2}, start_));
        const auto port_030_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::widened_validity_hgl(wiring_, input_029_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_030_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_032_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        ::hglrt::testing::expect_same(left_031_, right_032_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_045_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_033_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false};
        const auto trace_035_ = ::hglrt::testing::Dense<::hgraph::Int>{1, ::std::nullopt};
        const auto trace_037_ = ::hglrt::testing::Dense<::hgraph::Int>{2, ::std::nullopt};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_034_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_033_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_036_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_035_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_038_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_037_, start_));
        const auto argument_039_ = input_034_;
        const auto argument_040_ = input_036_;
        const auto argument_041_ = input_038_;
        const auto port_042_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::branch_widened_hgl(wiring_, argument_039_, argument_040_, argument_041_);
        struct held_043_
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
        const auto result_044_ = port_042_;
        ::hgraph::wire<held_043_>(wiring_, result_044_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1i64_1_1hgl(wiring_, result_044_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_046_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{1}, ::std::optional<::hgraph::Int>{2}};
        ::hglrt::testing::expect_same(left_045_, right_046_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_049_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_047_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hgraph::Int>{3}, start_));
        const auto port_048_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::captured_shown_hgl(wiring_, input_047_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_048_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_050_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"3"}};
        ::hglrt::testing::expect_same(left_049_, right_050_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_060_ = ::hglrt::testing::evaluate<::std::optional<::hgraph::Int>>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_051_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const auto trace_053_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_052_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_051_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_054_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_053_, start_));
        const auto argument_055_ = input_052_;
        const auto argument_056_ = input_054_;
        const auto port_057_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::picked_hgl(wiring_, argument_055_, argument_056_);
        struct held_058_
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
        const auto result_059_ = port_057_;
        ::hgraph::wire<held_058_>(wiring_, result_059_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_1i64_1_1hgl(wiring_, result_059_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_061_ = ::hglrt::testing::Dense<::std::optional<::hgraph::Int>>{::std::optional<::hgraph::Int>{1}, ::std::optional<::hgraph::Int>{2}};
        ::hglrt::testing::expect_same(left_060_, right_061_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_069_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_062_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const auto trace_064_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 0, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_063_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_062_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_065_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_064_, start_));
        const auto argument_066_ = input_063_;
        const auto argument_067_ = input_065_;
        const auto port_068_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::picked_validity_hgl(wiring_, argument_066_, argument_067_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_068_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_070_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        ::hglrt::testing::expect_same(left_069_, right_070_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_078_ = ::hglrt::testing::evaluate<::hgraph::Str>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_071_ = ::hglrt::testing::Dense<::hgraph::Bool>{true};
        const auto trace_073_ = ::hglrt::testing::Dense<::hgraph::Int>{1, 2};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_072_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_071_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_074_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_073_, start_));
        const auto argument_075_ = input_072_;
        const auto argument_076_ = input_074_;
        const auto port_077_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::captured_pick_hgl(wiring_, argument_075_, argument_076_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_str_hgl(wiring_, port_077_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_079_ = ::hglrt::testing::Dense<::hgraph::Str>{::hgraph::Str{"1"}, ::hgraph::Str{"2"}};
        ::hglrt::testing::expect_same(left_078_, right_079_);
    }();
}

void a_raised_error_keeps_its_provenance_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hgraph::DateTime first_hgl = ::hglrt::add__datetime_duration(::hgl::core_hgl::m_::earliest_start_hgl(), ::hgraph::TimeDelta{1});
    ::hglrt::testing::statement();
    [&] {
        const auto left_07_ = ::hglrt::testing::evaluate<::hgraph::DateTime>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const auto trace_00_ = ::hglrt::testing::Dense<::hgraph::Int>{8, ::hglrt::neg__i64(1)};
        const auto trace_02_ = ::hglrt::testing::Dense<::hgraph::Bool>{::std::nullopt, ::std::nullopt, ::std::nullopt, true};
        const ::hgraph::Port<::hgraph::TS<::hgraph::Int>> input_01_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_i64_hgl(wiring_, ::hglrt::testing::replay_items(trace_00_, start_));
        const ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> input_03_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_bool_hgl(wiring_, ::hglrt::testing::replay_items(trace_02_, start_));
        const auto argument_04_ = input_01_;
        const auto argument_05_ = input_03_;
        const auto port_06_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::provenance_hgl(wiring_, argument_04_, argument_05_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_datetime_hgl(wiring_, port_06_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_08_ = ::hglrt::testing::Dense<::hgraph::DateTime>{::std::nullopt, ::std::nullopt, ::std::nullopt, first_hgl};
        ::hglrt::testing::expect_same(left_07_, right_08_);
    }();
}

void tag_tests_of_a_connection_hgl()
{
    ::hglrt::testing::statement();
    [[maybe_unused]] const ::hglrt::error bad_hgl = ::hglrt::make_error(::hgraph::Str{"negative price"}, ::std::nullopt);
    ::hglrt::testing::statement();
    [&] {
        const auto left_02_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> input_00_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1result_1i64_1_1error_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::result<::hgraph::Int>>{::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{5}}, ::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{::std::unexpect, bad_hgl}}, ::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{::std::unexpect, bad_hgl}}, ::std::nullopt, ::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{7}}}, start_));
        const auto port_01_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::failed_hgl(wiring_, input_00_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_01_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_03_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true, true, ::std::nullopt, false};
        ::hglrt::testing::expect_same(left_02_, right_03_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_06_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::hglrt::result<::hgraph::Int>>> input_04_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1result_1i64_1_1error_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::hglrt::result<::hgraph::Int>>{::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{5}}, ::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{::std::unexpect, bad_hgl}}, ::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{::std::unexpect, bad_hgl}}, ::std::nullopt, ::hglrt::result<::hgraph::Int>{::hglrt::result<::hgraph::Int>{7}}}, start_));
        const auto port_05_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::passed_hgl(wiring_, input_04_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_05_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_07_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, false, ::std::nullopt, true};
        ::hglrt::testing::expect_same(left_06_, right_07_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_010_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>>> input_08_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1result_1i64_1_1_1str_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>>{::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>{::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>{::std::nullopt}}, ::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>{::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>{::std::unexpect, ::hgraph::Str{"x"}}}, ::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>{::std::expected<::std::optional<::hgraph::Int>, ::hgraph::Str>{1}}}, start_));
        const auto port_09_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::passed_text_hgl(wiring_, input_08_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_09_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_011_ = ::hglrt::testing::Dense<::hgraph::Bool>{true, false, true};
        ::hglrt::testing::expect_same(left_010_, right_011_);
    }();
    ::hglrt::testing::statement();
    [&] {
        const auto left_014_ = ::hglrt::testing::evaluate<::hgraph::Bool>([&](::hgraph::Wiring& wiring_, [[maybe_unused]] ::hgraph::DateTime start_) {
        const ::hgraph::Port<::hgraph::TS<::std::expected<::hgraph::Str, ::hgraph::Str>>> input_012_ = ::hgl::core_hgl::m_::w_::i_::replay_hgl::of_1result_1str_1_1str_1_1hgl(wiring_, ::hglrt::testing::replay_items(::hglrt::testing::Dense<::std::expected<::hgraph::Str, ::hgraph::Str>>{::std::expected<::hgraph::Str, ::hgraph::Str>{::std::expected<::hgraph::Str, ::hgraph::Str>{::hgraph::Str{"a"}}}, ::std::expected<::hgraph::Str, ::hgraph::Str>{::std::expected<::hgraph::Str, ::hgraph::Str>{::std::unexpect, ::hgraph::Str{"x"}}}}, start_));
        const auto port_013_ = ::hgl::demo_hgl::lifting_hgl::m_::w_::failed_text_hgl(wiring_, input_012_);
        ::hgl::core_hgl::m_::w_::i_::record_hgl::of_bool_hgl(wiring_, port_013_, ::hgraph::Str{::hglrt::testing::run_output});
    });
        const auto right_015_ = ::hglrt::testing::Dense<::hgraph::Bool>{false, true};
        ::hglrt::testing::expect_same(left_014_, right_015_);
    }();
}

}  // namespace hgl::demo_hgl::lifting_hgl::m_::t_
