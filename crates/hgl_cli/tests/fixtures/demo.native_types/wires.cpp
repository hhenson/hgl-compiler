#include "wires.hpp"

#include <functional>
#include <memory>
#include <string>
#include <utility>

namespace hgl_native::demo_hgl::wires_hgl::n_
{
struct Wire_hgl::data
{
    ::hgraph::Int number;
    /// No part of what makes two wires equal.
    Address_hgl peer;
};

bool Wire_hgl::same(const data& lhs, const data& rhs) { return lhs.number == rhs.number; }
::std::size_t Wire_hgl::hash(const data& value) { return ::std::hash<::hgraph::Int>{}(value.number); }
::hgraph::Str Wire_hgl::text(const data& value) { return "wire " + ::std::to_string(value.number); }
::hgraph::Int Wire_hgl::number_hgl(const data& value) { return value.number; }
Address_hgl Wire_hgl::peer_hgl(const data& value) { return value.peer; }
Route_hgl Wire_hgl::route_hgl(const data& value) { return {value.peer, {}, Side_hgl::far_hgl}; }
::std::tuple<::hgraph::Str, ::hgraph::Int> Wire_hgl::pair_hgl(const data& value)
{
    return {value.peer.host_hgl, value.peer.port_hgl};
}

Wire_hgl wire_hgl(::hgraph::Int number, const Address_hgl& peer)
{
    return {::std::make_shared<const Wire_hgl::data>(number, peer)};
}
::hgraph::Int number_of_hgl(const Wire_hgl& one) { return one.held->number; }
Wire_hgl joined_hgl(const Wire_hgl& one, const Wire_hgl& other)
{
    return wire_hgl(one.held->number + other.held->number, one.held->peer);
}
Route_hgl moved_hgl(const Route_hgl& route, const ::hgraph::Str& host)
{
    auto moved = route;
    moved.by_hgl.push_back(::std::exchange(moved.to_hgl.host_hgl, host));
    moved.side_hgl = route.side_hgl == Side_hgl::near_hgl ? Side_hgl::far_hgl : Side_hgl::near_hgl;
    return moved;
}
Wire_hgl lost_hgl(::hgraph::Int) { return {}; }
}
