#include "sides.hpp"

namespace hgl_native::demo_hgl::sides_hgl::n_
{
struct Wire_hgl::data
{
};
bool Wire_hgl::same(const data&, const data&) { return true; }
::std::size_t Wire_hgl::hash(const data&) { return 0; }
::hgraph::Str Wire_hgl::text(const data&) { return "wire"; }
Side_hgl Wire_hgl::side_hgl(const data&) { return static_cast<Side_hgl>(9); }
Peer_hgl Wire_hgl::peer_hgl(const data&) { return {static_cast<Side_hgl>(9)}; }
Wire_hgl wire_hgl() { return {::std::make_shared<const Wire_hgl::data>()}; }
}
