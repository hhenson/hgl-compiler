#include "outcomes.hpp"

namespace hgl_native::demo_hgl::outcomes_hgl::n_
{
struct Wire_hgl::data
{
    ::hgraph::Int number;
};
bool Wire_hgl::same(const data& lhs, const data& rhs) { return lhs.number == rhs.number; }
::std::size_t Wire_hgl::hash(const data&) { return 0; }
::hgraph::Str Wire_hgl::text(const data&) { return "wire"; }
::hglrt::result<::hgraph::Int> Wire_hgl::outcome_hgl(const data& value) { return value.number; }
Wire_hgl wire_hgl(::hgraph::Int number) { return {::std::make_shared<const Wire_hgl::data>(number)}; }
}
