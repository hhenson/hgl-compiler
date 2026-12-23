// Written by hgl prepare, format 1: the provider of module notes.venue for hgraph. Do not edit.
#pragma once

#include <hglrt/connector.h>
#include <hgraph/types/primitive_types.h>
#include <memory>

namespace hgl_native::notes_hgl::venue_hgl::n_
{
struct simulated_hgl
{
    struct options
    {
        ::hgraph::Float first_hgl;
    };
    using connector = ::hglrt::connector<::hgraph::Float>;

    /// The one function the author defines.
    static ::std::unique_ptr<simulated_hgl> make(const options& given, connector& out);

    virtual ~simulated_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
    virtual void on_input(const ::hgraph::Str& value) = 0;
};
}
