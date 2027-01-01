// What a reader outside a temporal `if` or `switch` gets as a branch is
// selected (control.h; CTRL-13, CTRL-14, CTRL-15).

#include "list_growth.h"

#include <hglrt/control.h>
#include <hglrt/timing.h>

#include <hgraph/runtime/nested_bindings.h>
#include <hgraph/types/graph_wiring.h>
#include <hgraph/types/metadata/type_registry.h>
#include <hgraph/types/time_series/ts_input/target_link.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <functional>
#include <optional>
#include <string_view>
#include <typeinfo>
#include <utility>
#include <vector>

namespace hglrt::keyed_detail {

void note_dictionary_terminal(const hgraph::NodeView& node, hgraph::DateTime now) {
    const auto graph = node.graph();
    if (graph.parent_kind() != hgraph::GraphParentKind::Nested) {
        return;
    }
    const auto result = graph.as_nested().parent_node().output(now);
    if (result.schema() != node.output(now).schema()) {
        return;
    }
    const auto owner = hgraph::resolve_forwarding_source(result.borrowed_ref());
    if (owner.bound() && !owner.forwarding()) {
        detail::ListGrowth::record_terminal(owner.data_view(), now, node.pointer());
    }
}

} // namespace hglrt::keyed_detail

namespace hglrt::detail {
namespace {

constexpr const char* selected_result_name = "hgl.selected_result";
constexpr const char* branch_result_name = "hgl.branch_result";

/// The place of each input of a selected result, and the one of a branch's.
constexpr std::size_t selector_input = 0;
constexpr std::size_t result_input = 1;
constexpr std::size_t selection_input = 2;
constexpr std::size_t branch_input = 0;

/// What a selected result keeps between its evaluations.
struct Selected {
    /// The selector's value whose branch it sampled, none where no branch is
    /// selected.
    hgraph::Value key;
    /// CTRL-13: a link can keep an old publication stamp across a gap.
    /// Only a publication since the last empty selection can be lost.
    hgraph::DateTime last_empty = hgraph::MIN_DT;
    /// The cycle in which a reader needed a wake for such a loss.
    hgraph::DateTime withdrawn_at = hgraph::MIN_DT;
    /// CTRL-13.6: a switch can reuse its collection storage across a gap.
    bool without_collection = false;
    /// The last cycle in which a selection in the selected branch sampled the
    /// result it gives this one, and that selection.
    hgraph::DateTime sampled_within = hgraph::MIN_DT;
    hgraph::NodePtr within;
    /// The selected results of the graph around that this one is a branch's
    /// result of. They outlive it. Found at the first sample.
    std::optional<std::vector<hgraph::NodePtr>> outer;
};

Selected& selected_of(const hgraph::NodeView& node) {
    return *static_cast<Selected*>(node.runtime_cache());
}

bool is_named(const hgraph::NodeTypeMetaData* type, std::string_view name) {
    return type != nullptr && type->display_name != nullptr && type->display_name == name;
}

/// Whether `producer` is wired in a branch of `selection`, at any depth. The
/// selection itself counts: where each branch makes its own result, it holds a
/// copy of what the selected one publishes.
bool is_made_in(hgraph::NodeView producer, const hgraph::NodePtr& selection) {
    while (producer.valid() && !producer.pointer().same_state_as(selection)) {
        const auto graph = producer.graph();
        if (graph.parent_kind() != hgraph::GraphParentKind::Nested) {
            return false;
        }
        producer = graph.as_nested().parent_node();
    }
    return producer.valid();
}

/// `note_held` of `link` and of each link that follows it.
///
/// `producer_notified` is hgraph's own mark of a link that was there as its source
/// changed. hgraph clears it as the link leaves the source.
void note_link_held(hgraph::detail::TSInputTargetLinkStorage& link, hgraph::DateTime now, bool held) {
    if (link.structural_transition_time() != now && link.last_sample_time != now) {
        link.state_.producer_notified = held;
    }
    link.structural_ops().followers_list(link).for_each([now, held](hgraph::SlotObserver* follower) {
        note_link_held(static_cast<hgraph::detail::TSInputTargetLinkFollower*>(follower)->owner, now, held);
    });
}

/// CTRL-13, TIME-3: the new branch may give a forwarding endpoint that
/// shows nothing. Its own binding can reset the move record as it starts.
/// Wake readers of a publication since the last gap. A recorded withdrawal
/// already has its own wake.
void wake_withdrawn_readers(hgraph::detail::TSInputTargetLinkStorage& link, hgraph::DateTime now,
                            Selected& selected) {
    const auto last = link.tracking.last_modified_time;
    const auto* root = link.state()->active_root();
    if (root != nullptr && root->has_any_active() && selected.last_empty < last && last < now) {
        selected.withdrawn_at = now;
        link.state_.scheduling_notifier.notify(now);
    }
    link.structural_ops().followers_list(link).for_each([now, &selected](hgraph::SlotObserver* follower) {
        wake_withdrawn_readers(static_cast<hgraph::detail::TSInputTargetLinkFollower*>(follower)->owner, now, selected);
    });
}

bool is_set_or_dictionary(const hgraph::TSValueTypeMetaData* schema) {
    return schema->kind == hgraph::TSTypeKind::TSD || schema->kind == hgraph::TSTypeKind::TSS;
}

/// Whether `output`, which forwards, left another source in this cycle for one that
/// held no value yet, and is of a form whose delta names what its reader lost. hgraph
/// keeps the source left, and counts the move as no sample.
bool left_for_an_unset_source(const hgraph::TSOutputView& output) {
    const auto* schema = output.schema();
    const auto kind = schema->kind;
    if (kind != hgraph::TSTypeKind::TSS && kind != hgraph::TSTypeKind::TSD && kind != hgraph::TSTypeKind::TSL &&
        kind != hgraph::TSTypeKind::TSB) {
        return false;
    }
    const auto* link = hgraph::detail::target_link_storage(output.data_view());
    return link != nullptr && !schema->contains_window() &&
           link->structural_transition_time() == output.evaluation_time() &&
           link->previous_target_output().bound() && !link->sampled_structural_transition();
}

/// Sample every endpoint `output` forwards to that holds a value. The sample is
/// whole, also where the endpoint publishes a part of itself in this cycle.
///
/// CTRL-13: "What the branch's child graph publishes as it starts is such a
/// publication". An endpoint made in the selected branch of `selection` has
/// published all it holds in this cycle, and passes that as its own tick: a
/// window has its arrival (TYPE-11). That tick does not tell what the reader held
/// of the source before it (CTRL-13.2, CTRL-13.4). So a collection that holds no
/// window is sampled there too, where the reader had such a source.
void sample(const hgraph::TSOutputView& output, Selected& selected, bool after_gap = false) {
    if (output.schema()->kind == hgraph::TSTypeKind::REF) {
        // TIME-10: a `ref` reader follows the designation, which a change of
        // branch may leave as it is. An ordinary reader has the endpoint read
        // through it, and alone gets the sample.
        sample(output.through_reference(), selected);
        return;
    }
    if (output.forwarding()) {
        if (!output.valid()) {
            auto* link = hgraph::detail::mutable_target_link_storage(output.data_view());
            if (link != nullptr) {
                wake_withdrawn_readers(*link, output.evaluation_time(), selected);
            }
            return;
        }
        if (!output.forwarding_bound() || !output.forwarding_target().view(output.evaluation_time()).valid()) {
            return;
        }
        const auto owner = hgraph::resolve_forwarding_source(output.borrowed_ref());
        if (!is_made_in(owner.owner_node(), selected.within)) {
            note_held(output);
        } else if (after_gap) {
            // CTRL-13.5: a rebind would turn a new window arrival into a
            // sample. Keep the publication and tell each_lost_key that the
            // dictionary had no value before this cycle (CTRL-13.6).
            if (output.schema()->contains_window()) {
                ListGrowth::record_restart(owner.data_view(), output.evaluation_time());
                return;
            }
            // CTRL-13.6: the switch writes into its previous output. Take a
            // first sample even if the write reports pre-gap removals.
            if (auto* link = hgraph::detail::mutable_target_link_storage(output.data_view())) {
                note_link_held(*link, output.evaluation_time(), false);
            }
        } else if (!left_for_an_unset_source(output)) {
            return;
        }
        // A move recorded in this cycle survives the sample (CTRL-13.2, CTRL-13.4).
        static_cast<void>(output.resample_forwarding_target());
        return;
    }
    // A struct, a tuple or a fixed list forwards child by child. It may hold a
    // value in only some of them.
    const std::size_t children = output.data_view().indexed_child_count();
    for (std::size_t child = 0; child < children; ++child) {
        sample(output.indexed_child_at(child), selected);
    }
}

/// Whether the selector has a new value, or its first since it had none
/// (CTRL-2). A repeat of its value keeps the branch.
bool branch_changed(Selected& selected, const hgraph::TSInputView& selector) {
    if (!selector.valid()) {
        selected.key = hgraph::Value{};
        return false;
    }
    if (selected.key.has_value() && selected.key.equals(selector.value())) {
        return false;
    }
    selected.key = hgraph::Value{selector.value()};
    return true;
}

/// Whether `input` is bound to the output `source` or to a child of it.
bool reads(const hgraph::TSInputView& input, const hgraph::TSOutput* source) {
    const auto bound = input.bound_output();
    return bound.bound() && bound.output() == source;
}

/// The selected results around the branch that `node` is wired in, of the
/// connections it is the branch's result for.
std::vector<hgraph::NodePtr> selected_around(const hgraph::NodeView& node, hgraph::DateTime now) {
    std::vector<hgraph::NodePtr> found;
    const auto graph = node.graph();
    if (graph.parent_kind() != hgraph::GraphParentKind::Nested) {
        return found;
    }
    const auto* result = node.output(now).output();
    for (std::size_t inner = 0; inner < graph.node_count(); ++inner) {
        const auto branch = graph.node_at(inner);
        if (!is_named(branch.schema(), branch_result_name) ||
            !reads(branch.input(now).indexed_child_at(branch_input), result)) {
            continue;
        }
        const auto selection = graph.as_nested().parent_node();
        const auto around = selection.graph();
        const auto* source = selection.output(now).output();
        for (std::size_t outer = selection.node_index() + 1; outer < around.node_count(); ++outer) {
            const auto candidate = around.node_at(outer);
            if (is_named(candidate.schema(), selected_result_name) &&
                candidate.scalars().equals(branch.scalars()) &&
                reads(candidate.input(now).indexed_child_at(selection_input), source)) {
                found.push_back(candidate.pointer());
            }
        }
    }
    return found;
}

/// The node of [`selected_result`]. Its output forwards to the endpoint of the
/// selection, which outlives the branches. Sets and dictionaries also track
/// whether the connection held a value before a change of branch.
struct SelectedResult {
    static void bind(const hgraph::NodeView& node, hgraph::DateTime now) {
        static_cast<void>(hgraph::bind_forwarding_output_tree_to_input(
            node.output(now), node.input(now).indexed_child_at(result_input), false,
            hgraph::ForwardingSourceMode::PreserveEndpoint));
    }

    static void start(const hgraph::NodeView& node, hgraph::DateTime) {
        selected_of(node) = Selected{};
        // No time is given: a binding made in a cycle is a sample in it, and
        // hides the arrival that a branch's own window has as the graph opens.
        bind(node, hgraph::MIN_DT);
    }

    static void evaluate(const hgraph::NodeView& node, hgraph::DateTime now) {
        bind(node, now);
        auto& selected = selected_of(node);
        const auto output = node.output(now);
        // CTRL-13.6: forget the old collection when the connection loses it.
        // Observe the result too: a silent branch can publish before the next
        // selection, in which case its value counts at that selection.
        const bool after_gap = selected.without_collection;
        selected.without_collection = is_set_or_dictionary(output.schema()) && !output.valid();
        const bool changed = branch_changed(selected, node.input(now).indexed_child_at(selector_input));
        if (!changed && selected.sampled_within != now) {
            return;
        }
        if (selected.sampled_within != now) {
            selected.within = node.input(now).indexed_child_at(selection_input).bound_output().owner_node().pointer();
        }
        sample(output, selected, after_gap);
        if (!output.valid()) {
            selected.last_empty = now;
        }
        // CTRL-13: "a tick of that value, its sample included, passes through
        // the outer `if` once". hgraph copies a branch's designation to the
        // selection around, and one that stays as it is carries no sample.
        if (!selected.outer) {
            selected.outer = selected_around(node, now);
        }
        for (const auto& around : *selected.outer) {
            const hgraph::NodeView outer{around};
            selected_of(outer).sampled_within = now;
            selected_of(outer).within = selected.within;
            outer.graph().schedule_node(outer.node_index(), now);
        }
    }
};

/// A round can return an input, a nested selection or a struct made of
/// separate connections. Bind before the first cycle so the binding itself does
/// not sample an arrival (CTRL-13).
struct RoundWindow {
    static void bind(const hgraph::NodeView& node, hgraph::DateTime now) {
        static_cast<void>(hgraph::bind_forwarding_output_tree_to_input(
            node.output(now), node.input(now).indexed_child_at(0), false,
            hgraph::ForwardingSourceMode::PreserveEndpoint));
    }

    static void start(const hgraph::NodeView& node, hgraph::DateTime) {
        bind(node, hgraph::MIN_DT);
    }
};

/// The node of [`branch_result`], which only marks the port it is given.
struct BranchResult {
    static void evaluate(const hgraph::NodeView&, hgraph::DateTime) {}
};

/// The schema of the output that `port` is of, or of a child of.
const hgraph::TSValueTypeMetaData* output_schema(const hgraph::WiringPortRef& port) {
    return port.peered_node()->builder.type().schema()->output_schema;
}

/// `port`, where it is a whole output, with the schema of that output. hgraph
/// gives a selection of its branches' inputs as a reference, under a port that
/// has the schema of what it designates.
hgraph::WiringPortRef as_given(hgraph::WiringPortRef port) {
    if (port.peered_path().empty()) {
        port.schema = output_schema(port);
    }
    return port;
}

hgraph::Value scalars_of(i64 result) { return hgraph::Value{hgraph::Int{result}}; }

/// Whether `port` is, or is a child of, a selected result.
bool is_selected_result(const hgraph::WiringPortRef& port) {
    return port.is_peered_source() && port.peered_output_kind() == hgraph::GraphEdgeSourceKind::Output &&
           is_named(port.peered_node()->builder.type().schema(), selected_result_name);
}

} // namespace

bool withdrawn_this_cycle(const hgraph::TSOutputView& source) {
    const auto owner = source.owner_node();
    return owner.valid() && is_named(owner.schema(), selected_result_name) &&
           selected_of(owner).withdrawn_at == source.evaluation_time();
}

bool is_in_selection_read(const hgraph::NodeView& node, const hgraph::TSInputView& reader, hgraph::DateTime now) {
    const auto source = reader.bound_output();
    if (!source.bound()) {
        return false;
    }
    auto selection = source.owner_node();
    if (selection.valid() && is_named(selection.schema(), selected_result_name)) {
        selection = selection.input(now).indexed_child_at(selection_input).bound_output().owner_node();
    }
    return selection.valid() && is_made_in(hgraph::NodeView{node.pointer()}, selection.pointer());
}

void note_held(const hgraph::TSOutputView& output) {
    if (auto* link = hgraph::detail::mutable_target_link_storage(output.data_view())) {
        note_link_held(*link, output.evaluation_time(), true);
    }
}

hgraph::WiringPortRef round_window(hgraph::Wiring& wiring, hgraph::WiringPortRef source) {
    auto& types = hgraph::TypeRegistry::instance();
    // The window, or what has it inside.
    const auto* window = types.dereference(source.schema);
    const std::array inputs{hgraph::graph_wiring_detail::adapt_source_for_input(wiring, window, source)};
    hgraph::NodeTypeMetaData schema;
    schema.display_name = "hgl.round_window";
    schema.node_kind = hgraph::NodeKind::Compute;
    schema.input_schema = types.un_named_tsb({{"window", window}});
    schema.output_schema = window;
    schema.output_endpoint_schema = hgraph::forwarding_output_endpoint_schema(window);
    schema.active_inputs = std::vector<std::size_t>{0};
    schema.valid_inputs = std::vector<std::size_t>{};
    hgraph::NodeTypeDescriptor descriptor;
    descriptor.schema = std::move(schema);
    descriptor.callbacks.start = &RoundWindow::start;
    descriptor.callbacks.evaluate = &RoundWindow::bind;
    return hgraph::graph_wiring_detail::add_concrete_node(
        wiring, typeid(RoundWindow), hgraph::NodeBuilder::from_descriptor(std::move(descriptor)), inputs,
        hgraph::Value{});
}

hgraph::WiringPortRef selected_result(hgraph::Wiring& wiring, hgraph::WiringPortRef selector,
                                      hgraph::WiringPortRef selection, hgraph::WiringPortRef result, i64 index) {
    auto& types = hgraph::TypeRegistry::instance();
    const auto* declared = types.dereference(result.schema);
    const std::array inputs{
        hgraph::graph_wiring_detail::adapt_source_for_input(wiring, types.dereference(selector.schema), selector),
        as_given(std::move(result)),
        as_given(std::move(selection)),
    };

    hgraph::NodeTypeMetaData schema;
    schema.display_name = selected_result_name;
    schema.node_kind = hgraph::NodeKind::Compute;
    schema.input_schema = types.un_named_tsb(
        {{"selector", inputs[0].schema}, {"result", inputs[1].schema}, {"selection", inputs[2].schema}});
    schema.output_schema = inputs[1].schema;
    schema.output_endpoint_schema = hgraph::forwarding_output_endpoint_schema(schema.output_schema);
    schema.scalar_schema = hgraph::scalar_descriptor<hgraph::Int>::value_meta();
    schema.active_inputs = is_set_or_dictionary(schema.output_schema)
                               ? std::vector{selector_input, result_input}
                               : std::vector{selector_input};
    // It also runs as the selector loses its value.
    schema.valid_inputs = std::vector<std::size_t>{};

    const std::array cache{hgraph::NodeStorageField{
        .name = hgraph::node_runtime_cache_field,
        .plan = &hgraph::MemoryUtils::plan_for<Selected>(),
    }};
    hgraph::NodeTypeDescriptor descriptor;
    descriptor.storage_plan = &hgraph::node_storage_plan_for(schema, cache);
    descriptor.schema = std::move(schema);
    descriptor.callbacks.start = &SelectedResult::start;
    descriptor.callbacks.evaluate = &SelectedResult::evaluate;
    auto selected = hgraph::graph_wiring_detail::add_concrete_node(
        wiring, typeid(SelectedResult), hgraph::NodeBuilder::from_descriptor(std::move(descriptor)), inputs,
        scalars_of(index));
    selected.schema = declared;
    return selected;
}

std::optional<hgraph::WiringPortRef> selected_child(hgraph::Wiring& wiring, const hgraph::WiringPortRef& whole,
                                                    const std::function<hgraph::WiringPortRef(hgraph::WiringPortRef)>& child) {
    if (!is_selected_result(whole)) {
        return std::nullopt;
    }
    const auto& node = *whole.peered_node();
    auto result = node.inputs[result_input].source;
    result.schema = whole.schema;
    return selected_result(wiring, node.inputs[selector_input].source, node.inputs[selection_input].source,
                           child(std::move(result)), node.builder.scalars().view().checked_as<hgraph::Int>());
}

bool has_own_part(const hgraph::WiringPortRef& result) {
    if (!result.is_structural_source()) {
        return result.is_peered_source();
    }
    return std::ranges::any_of(result.structural_children(), &has_own_part);
}

bool has_own_ticks(const hgraph::WiringPortRef& port) {
    if (!port.is_peered_source() || port.peered_output_kind() != hgraph::GraphEdgeSourceKind::Output) {
        return true;
    }
    const auto* type = port.peered_node()->builder.type().schema();
    return is_named(type, selected_result_name) || is_named(type, capture_result_name);
}

bool is_within_reference(const hgraph::WiringPortRef& result) {
    if (!result.is_peered_source() || result.peered_output_kind() != hgraph::GraphEdgeSourceKind::Output) {
        return false;
    }
    const auto* schema = output_schema(result);
    for (const std::size_t child : result.peered_path()) {
        switch (schema->kind) {
        case hgraph::TSTypeKind::REF:
            return true;
        case hgraph::TSTypeKind::TSB:
            schema = schema->fields()[child].type;
            break;
        case hgraph::TSTypeKind::TSL:
            schema = schema->element_ts();
            break;
        default:
            return false;
        }
    }
    return false;
}

bool branch_result(hgraph::Wiring& wiring, const hgraph::WiringPortRef& result, i64 index) {
    if (!is_selected_result(result) || !hgraph::TypeRegistry::contains_ref(output_schema(result))) {
        // hgraph forwards to an output that is no reference, with its samples.
        return false;
    }
    auto& types = hgraph::TypeRegistry::instance();
    const std::array inputs{
        as_given(hgraph::WiringPortRef::peered_source(result.peered_node(), {}, output_schema(result)))};
    hgraph::NodeTypeMetaData schema;
    schema.display_name = branch_result_name;
    schema.node_kind = hgraph::NodeKind::Sink;
    schema.input_schema = types.un_named_tsb({{"result", inputs[0].schema}});
    schema.scalar_schema = hgraph::scalar_descriptor<hgraph::Int>::value_meta();
    schema.active_inputs = std::vector<std::size_t>{};
    schema.valid_inputs = std::vector<std::size_t>{};
    hgraph::NodeTypeDescriptor descriptor;
    descriptor.schema = std::move(schema);
    descriptor.callbacks.evaluate = &BranchResult::evaluate;
    static_cast<void>(hgraph::graph_wiring_detail::add_concrete_node(
        wiring, typeid(BranchResult), hgraph::NodeBuilder::from_descriptor(std::move(descriptor)), inputs,
        scalars_of(index)));
    return true;
}

} // namespace hglrt::detail
