#include "streams.hpp"

#include <stdexcept>
#include <utility>

namespace hgl_native::demo_hgl::channels_hgl::streams_hgl::n_
{
namespace
{
/// Accepts two streams where it is told to listen, and gives each a piece of
/// what it is told to send.
struct Sockets final : sockets_hgl
{
    using Change = ::hglrt::dict_delta<::hgraph::Int, TcpEvent_hgl, TcpEvent_hgl::delta>;

    explicit Sockets(connector& out) : out{out} {}
    void start() override {}
    void stop() override {}
    void on_input(const TcpCommands_hgl& value) override
    {
        const TcpAddress_hgl& here = value.listen_hgl[0];
        const ::hglrt::bytes& data = value.send_hgl[0].data_hgl;
        const TcpEvent_hgl::delta accepted{.accepted_hgl = TcpAccepted_hgl{here, here}, .pressure_hgl = false};
        offer({.updated = {{1, accepted}, {2, accepted}}});
        offer({.updated = {{1, {.received_hgl = TcpPiece_hgl{data, false}}}}});
        offer({.updated = {{2, {.received_hgl = TcpPiece_hgl{data, true}}}}});
        offer({.updated = {{1, {.pressure_hgl = true}}}});
        offer({.removed = {2}});
    }
    void offer(Change change)
    {
        if (!out.try_send(::std::move(change))) { throw ::std::logic_error("an offer was refused"); }
    }
    connector& out;
};
}

::std::unique_ptr<sockets_hgl> sockets_hgl::make(const options&, connector& out)
{
    return ::std::make_unique<Sockets>(out);
}
}
