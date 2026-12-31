// Nodes that hgraph interns with no other (unique_nodes.h).
#include <hglrt/unique_nodes.h>

#include <hgraph/types/graph_wiring.h>

namespace hglrt::detail {

hgraph::WiringPortRef add_unique(hgraph::Wiring& wiring, std::type_index type, hgraph::NodeBuilder builder,
                                 std::span<const hgraph::WiringPortRef> inputs, hgraph::Value scalars) {
    // SVC-51, EXPR-9: build the input endpoint from the sources as `wire` does,
    // so a structural port (e.g. a struct literal at a `publish` call) wires
    // each field's source rather than assuming one peered output.
    const auto* node = builder.type().schema();
    builder.input_endpoint(hgraph::graph_wiring_detail::input_endpoint_for_sources(
        node != nullptr ? node->input_schema : nullptr, inputs));
    return wiring.add_unique_node(type, std::move(builder), inputs, std::move(scalars));
}

} // namespace hglrt::detail
