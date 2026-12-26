// The lifetime of a captured part (ERR-8, CTRL-2). Each running switch
// has its own selector in its enclosing graph, even when the same wiring
// runs in many map members. No mutable state belongs to the wiring.
#include "capture_run.h"
#include "map_entries.h"

#include <hglrt/capture.h>
#include <hglrt/keyed.h>

#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/nested_bindings.h>
#include <hgraph/types/graph_wiring.h>
#include <hgraph/types/metadata/type_registry.h>

#include <array>
#include <map>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string_view>

namespace hglrt::detail {

namespace {

constexpr const char* selector_name = "hgl.capture_key";

// Hosts embedded directly in an SDK executor have no testing::run
// observer. Tie their observer to the selector's graph lifetime.
struct LocalHosts final : InitialHosts {
    hgraph::GraphValue* owner = nullptr;
    void on_after_stop_graph(const hgraph::GraphView& graph) override {
        if (graph.node_count() && graph.node_at(0).graph_value() == owner) {
            graph.lifecycle_observers().remove(this);
        }
    }
};

struct Attempt {
    std::unique_ptr<LocalHosts> local;
    hgraph::DateTime ended_at{};
    hgraph::GraphValue* part = nullptr;
    i64 key = 0;
    bool initial = true;
    bool ended = false;

    // ERR-4, RUN-4: the SDK identifies a node in a particular activation.
    // A new activation of the same wiring still reports the original node.
    // Keep the first identity by wiring slot, scoped to this capture.
    std::map<std::size_t, std::string> origins;
    std::optional<error> replacement;

    void remember_origin(hgraph::GraphValue* graph, const error& failure, hgraph::DateTime now,
                         const std::optional<CaptureRun::Raised>& event) {
        replacement.reset();
        // An inner graph owns its own slots. Never attribute its failure
        // to a similarly named node of this graph.
        if (!event || event->operation.graph != graph || event->propagated ||
            !failure.context || failure.context->evaluation_time != now) {
            return;
        }
        const auto& identity = failure.context->node;
        const auto& first = origins.try_emplace(event->operation.slot, identity).first->second;
        if (first != identity) {
            replacement = failure;
            replacement->context->node = first;
        }
    }

    static Attempt& of(const hgraph::NodeView& selector) {
        return *static_cast<Attempt*>(selector.runtime_cache());
    }

    void publish(const hgraph::NodeView& selector, hgraph::DateTime now) const {
        const hgraph::Value value{key};
        static_cast<void>(selector.output(now).begin_mutation(now).copy_value_from(value.view()));
    }

    static void start(const hgraph::NodeView& selector, hgraph::DateTime) {
        of(selector) = Attempt{};
    }

    static void evaluate(const hgraph::NodeView& selector, hgraph::DateTime now) {
        auto& state = of(selector);
        if (!state.ended) {
            return;
        }
        // A real input tick can select a successor directly. Otherwise
        // detach the stopped child before the switch processes any input.
        if (selector.input(now).indexed_child_at(0).modified()) {
            state.initial = false;
            state.key = state.key == 1 ? 2 : 1;
            state.ended = false;
        } else {
            state.key = 0;
        }
        state.publish(selector, now);
    }
};

void finish(const hgraph::NodeView& selector, const error& raised, hgraph::DateTime now) {
    // ERR-8, ERR-17: context describes the original error, not the phase
    // raising it now. Keep the exception across every enclosing SDK catch.
    auto* run = CaptureRun::active;
    if (run) {
        run->rethrow_if_failed();
    }
    const auto event = run ? run->pending : std::nullopt;
    const bool propagated = event ? event->propagated : !run && propagated_failure();
    if ((event && event->operation.hook) ||
        (!propagated && raised.context && raised.context->phase != "evaluate")) {
        if (run) {
            const auto where = event ? event->where : std::source_location{};
            run->escaping = std::make_exception_ptr(Failure{raised, where});
            std::rethrow_exception(run->escaping);
        }
        throw hgraph::ExecutionFailure{raised};
    }
    auto& attempt = Attempt::of(selector);
    if (auto* part = std::exchange(attempt.part, nullptr)) {
        attempt.ended = true;
        attempt.ended_at = now;
        attempt.remember_origin(part, raised, now, event);
        if (run) {
            // The evaluation failure is caught. A stop failure now
            // starts a separate, escaping operation (ERR-17).
            run->pending.reset();
        }
        try {
            part->view().stop();
        } catch (...) {
            if (run && !run->escaping) {
                run->escaping = std::current_exception();
            }
            throw;
        }
        if (!attempt.initial && run) {
            run->retire(selector);
        }
    }
}

constexpr const char* result_name = "hgl.capture_result";

/// A switch withdraws its old result when the next branch is empty
/// (CTRL-13). ERR-8 instead keeps each field until it has a replacement.
/// Use the same whole-sample and subsequent delta operations as a map
/// member, including dictionary key removal and window history.
struct CaptureResult {
    bool following = false;

    static void publish_error(const hgraph::TSOutputView& output, const hgraph::TSInputView& source,
                              const hgraph::TSInputView& key, hgraph::DateTime now) {
        auto& attempt = Attempt::of(key.bound_output().owner_node());
        if (attempt.replacement) {
            const hgraph::Value value{*attempt.replacement};
            static_cast<void>(output.begin_mutation(now).copy_value_from(value.view()));
            attempt.replacement.reset();
        } else {
            hgraph::forward_delta(output, source);
        }
    }

    static void evaluate(const hgraph::NodeView& node, hgraph::DateTime now) {
        auto& state = *static_cast<CaptureResult*>(node.runtime_cache());
        const auto inputs = node.input(now);
        const auto key = inputs.indexed_child_at(1);
        const auto selector = key.bound_output().owner_node();
        auto& attempt = Attempt::of(selector);
        // ERR-8: a failed stop or construction must escape before either
        // field is published, including through another try host.
        if (attempt.local) {
            attempt.local->rethrow_if_failed();
        } else if (auto* run = CaptureRun::active) {
            run->rethrow_if_failed();
        }
        // Once the initial part has stopped, its host is never a source
        // again, even when a later input wakes the old SDK boundary.
        if (attempt.initial && attempt.ended && attempt.ended_at != now) {
            return;
        }
        const auto source = inputs.indexed_child_at(attempt.initial ? 0 : 2);
        const auto output = node.output(now);
        if (output.schema()->kind == hgraph::TSTypeKind::TS) {
            if (source.valid() && source.modified()) {
                publish_error(output, source, key, now);
            }
            return;
        }
        const auto failure = source.indexed_child_at(1);
        const bool failed = failure.valid() && failure.modified();
        if (failed) {
            publish_error(output.indexed_child_at(1), failure, key, now);
        }
        if (key.modified()) {
            state.following = false;
        }
        const auto value = source.indexed_child_at(0);
        const auto held = output.indexed_child_at(0);
        if (value.valid() && value.modified()) {
            if (value.schema()->kind == hgraph::TSTypeKind::TS ||
                value.schema()->kind == hgraph::TSTypeKind::REF) {
                hgraph::forward_delta(held, value);
            } else if (state.following) {
                keyed_detail::forward_map_entry(held, value);
            } else {
                // ERR-8.5: only now is there a replacement for the old
                // result. Clear history even in dynamic collection slots.
                clear_windows(held, WindowReset::Handover);
                keyed_detail::publish_map_entry(held, value);
            }
            state.following = true;
        } else if (!failed && state.following && !value.valid()) {
            keyed_detail::forward_map_entry(held, value);
        } else if ((state.following || attempt.initial) &&
                   keyed_detail::holds_dictionary(*value.schema())) {
            // SET-1: the initial membership exists even when every member
            // is silent. Only a valid successor may replace a held result.
            keyed_detail::forward_silent_keys(held, value);
        }
        if (failed) {
            state.following = false;
        }
    }
};

/// The first input of switch_ is its selector. Check the node before
/// accessing its private cache, including when switches are nested.
hgraph::NodeView selector_of(const hgraph::GraphView& branch, hgraph::DateTime now) {
    const auto host = branch.as_nested().parent_node();
    auto selector = host.input(now).indexed_child_at(0).bound_output().owner_node();
    if (!selector.valid() || !selector.schema() || !selector.schema()->display_name ||
        std::string_view{selector.schema()->display_name} != selector_name) {
        throw std::logic_error("capture branch has no lifetime selector");
    }
    return selector;
}

} // namespace

void InitialHosts::on_after_node_evaluation(const hgraph::NodeView& node) {
    const auto found = results.find(node.data());
    if (found == results.end()) {
        return;
    }
    const auto graph = node.graph();
    const auto now = graph.evaluation_time();
    const auto inputs = graph.node_at(found->second).input(now);
    const auto source = inputs.indexed_child_at(0);
    const auto selector = inputs.indexed_child_at(1).bound_output().owner_node();
    const auto& attempt = Attempt::of(selector);
    if (!attempt.initial || attempt.ended) {
        return;
    }
    const auto failure = source.schema()->kind == hgraph::TSTypeKind::TS
                             ? inputs.indexed_child_at(0) : source.indexed_child_at(1);
    if (failure.valid() && failure.modified()) {
        // stop() unregisters this host, so do not retain its iterator.
        try {
            finish(selector, failure.value().checked_as<error>(), now);
        } catch (...) {
            if (!escaping) {
                escaping = std::current_exception();
            }
        }
    }
}

void CapturePart::stop(hgraph::NodeView node) {
    if (auto* run = CaptureRun::active) {
        run->results.erase(node.graph().as_nested().parent_node().data());
    }
}

void CapturePart::start(hgraph::NodeView node, hgraph::DateTime now) {
    const auto boundary = node.graph().as_nested().parent_node();
    // The initial host feeds the result directly. A successor instead
    // runs inside the switch branch and gets its selector from that host.
    const auto graph = boundary.graph();
    for (std::size_t i = boundary.node_index() + 1; i < graph.node_count(); ++i) {
        const auto result = graph.node_at(i);
        const auto* schema = result.schema();
        if (schema && schema->display_name && std::string_view{schema->display_name} == result_name) {
            const auto inputs = result.input(now);
            if (inputs.indexed_child_at(0).bound_output().output() == boundary.output(now).output()) {
                auto& attempt = Attempt::of(inputs.indexed_child_at(1).bound_output().owner_node());
                attempt.part = node.graph_value();
                InitialHosts* hosts = CaptureRun::active;
                if (!hosts) {
                    attempt.local = std::make_unique<LocalHosts>();
                    attempt.local->owner = boundary.graph_value();
                    hosts = attempt.local.get();
                    graph.lifecycle_observers().add(hosts);
                }
                hosts->results[boundary.data()] = i;
                return;
            }
        }
    }
    Attempt::of(selector_of(graph, now)).part = node.graph_value();
}

void EndCapture::eval(hgraph::In<"failure", hgraph::TS<error>> failure, hgraph::NodeView node,
                      hgraph::DateTime now) {
    if (!failure.modified()) {
        return;
    }
    finish(selector_of(node.graph(), now), checked_value(failure), now);
}

/// Cached compute nodes accept invalid inputs and observe every input.
template <class State>
static hgraph::NodeTypeDescriptor cached_compute(const char* name,
                                                  const hgraph::TSValueTypeMetaData* inputs,
                                                  const hgraph::TSValueTypeMetaData* output,
                                                  std::size_t count) {
    hgraph::NodeTypeMetaData schema;
    schema.display_name = name;
    schema.node_kind = hgraph::NodeKind::Compute;
    schema.input_schema = inputs;
    schema.output_schema = output;
    std::vector<std::size_t> active;
    for (std::size_t i = 0; i < count; ++i) {
        active.push_back(i);
    }
    schema.active_inputs = std::move(active);
    schema.valid_inputs = std::vector<std::size_t>{};
    const std::array cache{hgraph::NodeStorageField{
        .name = hgraph::node_runtime_cache_field,
        .plan = &hgraph::MemoryUtils::plan_for<State>(),
    }};
    hgraph::NodeTypeDescriptor descriptor;
    descriptor.storage_plan = &hgraph::node_storage_plan_for(schema, cache);
    descriptor.schema = std::move(schema);
    descriptor.callbacks.evaluate = &State::evaluate;
    return descriptor;
}

hgraph::Port<CaptureKey> capture_key(hgraph::Wiring& wiring, const hgraph::Port<CaptureKey>& ticks) {
    if (CaptureRun::active) {
        CaptureRun::active->needed = true;
    }
    const std::array inputs{ticks.erased()};
    auto& types = hgraph::TypeRegistry::instance();
    auto descriptor = cached_compute<Attempt>(selector_name, types.un_named_tsb({{"ticks", inputs[0].schema}}),
                                              inputs[0].schema, inputs.size());
    descriptor.callbacks.start = &Attempt::start;
    auto builder = hgraph::NodeBuilder::from_descriptor(std::move(descriptor));
    builder.input_endpoint(hgraph::graph_wiring_detail::input_endpoint_for_sources(
        builder.type().schema()->input_schema, inputs));
    return hgraph::Port<CaptureKey>{wiring, wiring.add_unique_node(
        typeid(Attempt), std::move(builder), inputs, hgraph::Value{})};
}

hgraph::WiringPortRef capture_result(hgraph::Wiring& wiring, hgraph::WiringPortRef initial,
                                     hgraph::WiringPortRef branch, const hgraph::Port<CaptureKey>& key,
                                     const hgraph::WiringPortRef* moved) {
    std::vector<hgraph::WiringPortRef> inputs{std::move(initial), key.erased(), std::move(branch)};
    auto& types = hgraph::TypeRegistry::instance();
    const auto* schema = types.un_named_tsb({{"initial", inputs[0].schema}, {"key", inputs[1].schema},
                                             {"branch", inputs[2].schema}});
    if (moved) {
        inputs.push_back(*moved);
        schema = types.un_named_tsb({{"initial", inputs[0].schema}, {"key", inputs[1].schema},
                                     {"branch", inputs[2].schema}, {"keys", inputs[3].schema}});
    }
    auto descriptor = cached_compute<CaptureResult>(result_name, schema, inputs[0].schema, inputs.size());
    return hgraph::graph_wiring_detail::add_concrete_node(
        wiring, typeid(CaptureResult), hgraph::NodeBuilder::from_descriptor(std::move(descriptor)),
        inputs, hgraph::Value{});
}

const hgraph::WiringInstance* capture_host(const hgraph::WiringInstance* result, bool successor) {
    const auto* schema = result ? result->builder.type().schema() : nullptr;
    if (schema && schema->display_name && std::string_view{schema->display_name} == result_name) {
        return result->inputs[successor ? 2 : 0].source.peered_node();
    }
    return result;
}

} // namespace hglrt::detail
