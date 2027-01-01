// Written by hgl prepare, format 3: the provider of module examples.venue_requests for hgraph. Do not edit.
#pragma once

#include <hglrt/connector.h>
#include <hglrt/service_ids.h>
#include <hglrt/values.h>
#include <memory>
#include <optional>
#include <tuple>

namespace hgl_native::examples_hgl::venue_requests_hgl::n_
{
struct Receipt_hgl
{
    ::hglrt::requestor_id client_hgl;
    ::hglrt::request_id request_hgl;
    ::std::optional<::hglrt::request_id> last_hgl;
};

struct Query_hgl
{
    ::std::tuple<::hglrt::requestor_id, ::hglrt::request_id> key_hgl;
};

struct simulated_receipts_hgl
{
    struct options
    {
    };
    using connector = ::hglrt::connector<::hgl_native::examples_hgl::venue_requests_hgl::n_::Receipt_hgl>;

    /// The one function the author defines.
    static ::std::unique_ptr<simulated_receipts_hgl> make(const options& given, connector& out);

    virtual ~simulated_receipts_hgl() = default;
    virtual void start() = 0;
    virtual void stop() = 0;
    virtual void on_input(const ::hglrt::list<::hgl_native::examples_hgl::venue_requests_hgl::n_::Query_hgl>& value) = 0;
};
}
