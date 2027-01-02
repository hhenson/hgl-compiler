// Written by hgl prepare, format 6: the provider of module examples.venue_book for hgraph. Do not edit.
#pragma once

#include <hglrt/collections.h>
#include <hglrt/connector.h>
#include <hgraph/types/primitive_types.h>
#include <memory>

namespace hgl_native::examples_hgl::venue_book_hgl::n_
{
struct simulated_book_hgl
{
    struct options
    {
        ::hgraph::Float first_hgl;
    };
    using connector = ::hglrt::connector<::hglrt::dict_delta<::hgraph::Str, ::hgraph::Float>>;

    /// The one function the author defines.
    static ::std::unique_ptr<simulated_book_hgl> make(const options& given, connector& out);

    virtual ~simulated_book_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
    virtual void on_input(const ::hglrt::set_delta<::hgraph::Str>& value) = 0;
};
}
