// Written by hgl prepare, format 2: the provider of module examples.venue_link for hgraph. Do not edit.
#pragma once

#include <hglrt/collections.h>
#include <hglrt/connector.h>
#include <hgraph/types/primitive_types.h>
#include <memory>

namespace hgl_native::examples_hgl::venue_link_hgl::n_
{
struct Quote_hgl
{
    ::hgraph::Str symbol_hgl;
    ::hgraph::Float bid_hgl;
    ::hgraph::Float ask_hgl;
};

struct simulated_venue_hgl
{
    struct options
    {
        ::hgraph::Float first_hgl;
        ::hgraph::Int quotes_hgl;
        ::hgraph::Int max_ahead_hgl;
    };
    using connector = ::hglrt::connector<::hgl_native::examples_hgl::venue_link_hgl::n_::Quote_hgl>;

    /// The one function the author defines.
    static ::std::unique_ptr<simulated_venue_hgl> make(const options& given, connector& out);

    virtual ~simulated_venue_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
    virtual void on_input(const ::hglrt::set<::hgraph::Str>& value) = 0;
};
}
