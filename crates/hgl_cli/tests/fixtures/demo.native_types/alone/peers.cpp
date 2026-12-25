#include "peers.hpp"

namespace hgl_native::demo_hgl::peers_hgl::n_
{
struct Wire_hgl::data
{
};
bool Wire_hgl::same(const data&, const data&) { return true; }
::std::size_t Wire_hgl::hash(const data&) { return 0; }
::hgraph::Str Wire_hgl::text(const data&) { return "wire"; }
::hglrt::list<Address_hgl> Wire_hgl::peers_hgl(const data&) { return {Address_hgl{7}}; }
Wire_hgl wire_hgl() { return {::std::make_shared<const Wire_hgl::data>()}; }
}
