// The lifetime of a captured part (ERR-8, CTRL-2). Each capture that runs has
// its own selector in its enclosing graph, even when the same wiring runs in
// many map members. No mutable state belongs to the wiring.
//
// TIME-2: the two hosts read the selector by an edge that gives no rank, so
// the arguments alone give them theirs. What chooses a new part is in the second.
#include "capture_run.h"
#include "map_entries.h"

#include <hglrt/capture.h>
#include <hglrt/keyed.h>
#include <hglrt/list_endpoints.h>
#include <hglrt/references.h>

#include <hgraph/runtime/graph.h>
#include <hgraph/runtime/nested_bindings.h>
#include <hgraph/runtime/nested_graph_node.h>
#include <hgraph/runtime/raising_node.h>
#include <hgraph/types/graph_wiring.h>
#include <hgraph/types/metadata/debug_descriptor.h>
#include <hgraph/types/metadata/type_registry.h>
#include <hgraph/types/subgraph_wiring.h>
#include <hgraph/types/time_series/ts_output/forwarding.h>

#include <algorithm>
#include <array>
#include <cstddef>
#include <exception>
#include <map>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace hglrt::detail {

namespace {

constexpr const char* selector_name = "hgl.capture_attempt";
constexpr const char* choice_name = "hgl.capture_key";

/// ERR-8.5: what the result designated as its part ended. A reference made of
/// separate ones (EXPR-9) can name outside and local endpoints together, so
/// each position has an entry of its own in `parts`.
struct EndedEndpoint {
    bool outside = false;
    // Whether the endpoint held a value then. No designation is none.
    bool valued = false;
    // The failing pass binds `.value` to the same endpoint by another route.
    // hgraph shows that as a tick, which the endpoint did not have.
    bool silent = false;
    std::vector<EndedEndpoint> parts;
};

/// A designation as it outlasts the part, with what it names.
struct Settled {
    hgraph::TimeSeriesReference reference;
    EndedEndpoint end;
};

struct Attempt {
    hgraph::DateTime ended_at{};
    // When the part last started with a sample of its inputs: a restart, or a
    // first attempt in a branch selected then (CTRL-2).
    hgraph::DateTime sampled_at = hgraph::MIN_DT;
    hgraph::GraphValue* part = nullptr;
    i64 key = 0;
    // How many parts were started after the first.
    i64 number = 0;
    bool initial = true;
    bool ended = false;

    // ERR-4, RUN-4: the SDK identifies a node in a particular activation.
    // A new activation of the same wiring still reports the original node.
    // Keep the first identity by wiring slot, scoped to this capture.
    std::map<std::size_t, std::string> origins;

    // ERR-7, FN-16: what the call returned last, whether this attempt has
    // returned a designation, the part's reader of it and its holder here.
    std::optional<hgraph::TimeSeriesReference> designation;
    bool designated = false;
    // The final designation, read while the part still owns its nodes.
    EndedEndpoint end;
    // `designation` settled as `.value` last ticked. A branch that gave it can
    // be gone when the part fails.
    std::optional<Settled> settled;
    // CTRL-6: when the selection that gives the result last matched no case.
    hgraph::DateTime unmatched_at = hgraph::MIN_DT;
    std::optional<hgraph::NodePtr> reader;
    std::optional<hgraph::NodePtr> holder;
    // The node in the restart host that chooses the part its switch runs.
    std::optional<hgraph::NodePtr> choice;
    std::optional<error> replacement;

    void remember_origin(hgraph::GraphValue* graph, const error& failure, hgraph::DateTime now,
                         const std::optional<CaptureRun::Raised>& event) {
        replacement = failure;
        // An inner graph owns its own slots. Never attribute its failure
        // to a similarly named node of this graph.
        if (!event || event->operation.graph != graph || event->propagated ||
            !failure.context || failure.context->evaluation_time != now) {
            return;
        }
        const auto& identity = failure.context->node;
        const auto& first = origins.try_emplace(event->operation.slot, identity).first->second;
        if (first != identity) {
            replacement->context->node = first;
        }
    }

    static Attempt& of(const hgraph::NodeView& selector) {
        return *static_cast<Attempt*>(selector.runtime_cache());
    }

    static void start(const hgraph::NodeView& selector, hgraph::DateTime) {
        of(selector) = Attempt{};
    }

    /// It has no input and asks for no evaluation. Its output only tells its
    /// readers where the lifetime is.
    static void evaluate(const hgraph::NodeView&, hgraph::DateTime) {}
};

/// The selector that the first input of `reader` comes from.
hgraph::NodeView selector_read(const hgraph::NodeView& reader, hgraph::DateTime now) {
    return reader.input(now).indexed_child_at(0).bound_output().owner_node();
}

/// ERR-8.3: the key of the switch in the restart host: 0 for no part, else 1 and
/// 2 in turn, so that each new part is another branch.
struct AttemptChoice {
    static void start(const hgraph::NodeView& choice, hgraph::DateTime now) {
        Attempt::of(selector_read(choice, now)).choice = choice.pointer();
    }

    static void evaluate(const hgraph::NodeView& choice, hgraph::DateTime now) {
        auto& attempt = Attempt::of(selector_read(choice, now));
        // ERR-8: nothing starts a part in the cycle in which one failed. The two
        // hosts have one rank, so the first can have failed just before this.
        if (!attempt.ended || attempt.ended_at == now) {
            return;
        }
        // A real input tick can select a successor directly. Otherwise
        // detach the stopped child before the switch processes any input.
        if (choice.input(now).indexed_child_at(1).modified()) {
            attempt.initial = false;
            attempt.key = attempt.key == 1 ? 2 : 1;
            ++attempt.number;
            attempt.ended = false;
        } else {
            attempt.key = 0;
        }
        const hgraph::Value value{attempt.key};
        static_cast<void>(choice.output(now).begin_mutation(now).copy_value_from(value.view()));
    }
};

bool produced_inside(hgraph::NodeView producer, const void* graph_data);

/// Read `reference` before the graph at `graph_data` stops.
EndedEndpoint ended_endpoint(const hgraph::TimeSeriesReference& reference, const void* graph_data,
                             hgraph::DateTime now) {
    EndedEndpoint end;
    if (reference.is_non_peered()) {
        for (const auto& item : reference.items()) {
            end.parts.push_back(ended_endpoint(item, graph_data, now));
        }
    } else if (reference.is_peered()) {
        const auto target = reference.target_output().view(now);
        end.outside = target.bound() && !produced_inside(target.owner_node(), graph_data);
        end.valued = target.valid();
    }
    return end;
}

/// ERR-8.5: `reference`, a designation of the part at `graph_data`, as it goes
/// on without it. What a selection gives of an argument is designated through an
/// endpoint in the part that forwards to the one outside. That route ends with the
/// part, so the reference then names the endpoint outside itself.
Settled settle(hgraph::TimeSeriesReference reference, const void* graph_data, hgraph::DateTime now) {
    static_cast<void>(reference.release_expired_peers());
    Settled settled{.reference = reference, .end = ended_endpoint(reference, graph_data, now)};
    if (!reference.is_peered() || settled.end.outside) {
        return settled;
    }
    const auto target = reference.target_output().view(now);
    if (!target.bound()) {
        return settled;
    }
    auto source = hgraph::resolve_forwarding_source(target.borrowed_ref());
    if (source.bound() && !produced_inside(source.owner_node(), graph_data)) {
        settled.end.outside = true;
        settled.reference = hgraph::TimeSeriesReference{source};
    }
    return settled;
}

/// CTRL-13: a selection can move to another endpoint and keep its designation.
/// Each move wakes the reader of `.value`, which settles it again while the
/// branch is there. A designation of an endpoint outside itself does not move.
void settle_again(Attempt& attempt, hgraph::DateTime now) {
    if (!attempt.part || !attempt.designated || !attempt.settled || !attempt.designation->is_peered() ||
        (attempt.settled->end.outside && attempt.settled->reference == *attempt.designation)) {
        return;
    }
    attempt.settled = settle(*attempt.designation, attempt.part->view().data(), now);
}

/// Whether `reference` names an endpoint that has not ticked in this cycle.
bool names_silent(const hgraph::TimeSeriesReference& reference, hgraph::DateTime now) {
    if (!reference.is_peered()) {
        return false;
    }
    const auto target = reference.target_output().view(now);
    return target.bound() && !target.data_view().modified(now);
}

/// Whether `reference` names nothing that holds a value, as the result of a
/// selection does once it has left its branch for one that matches no case.
bool names_nothing(const hgraph::TimeSeriesReference& reference, const void* graph_data, hgraph::DateTime now) {
    if (reference.is_non_peered()) {
        return std::ranges::any_of(reference.items(), [&](const auto& item) {
            return names_nothing(item, graph_data, now);
        });
    }
    if (!reference.is_peered()) {
        return true;
    }
    const auto target = reference.target_output().view(now);
    return !target.bound() || (!target.valid() && produced_inside(target.owner_node(), graph_data));
}

/// `end`, where each endpoint of the part's own leaves the value it gave. Its
/// branch has stopped, and that withdraws nothing (ERR-8.5).
EndedEndpoint keeping_values(EndedEndpoint end) {
    end.valued = true;
    for (auto& part : end.parts) {
        part = keeping_values(std::move(part));
    }
    return end;
}

void finish(const hgraph::NodeView& selector, error raised, hgraph::DateTime now) {
    // ERR-8, ERR-17: only a failure of an evaluation gets here, as
    // `evaluate_part` lets those of a start or a stop out. The phase in the
    // context can be another: that of the error's origin (ERR-4).
    auto* run = CaptureRun::active;
    if (run && run->escaping) {
        std::rethrow_exception(run->escaping);
    }
    const auto event = run ? run->raise_of(raised) : std::nullopt;
    if (event) {
        raised.place = event->failure.place;
    }
    auto& attempt = Attempt::of(selector);
    if (auto* part = std::exchange(attempt.part, nullptr)) {
        attempt.ended = true;
        attempt.ended_at = now;
        attempt.remember_origin(part, raised, now, event);
        // ERR-8: preserve the last write even if failure cut off the reader.
        // Only ReturnedDesignation schedules the holder. It runs after the
        // producer, so it cannot observe an intermediate write (TIME-2, TIME-7).
        // A service reply cannot re-enter the host: services::close ranks
        // the reply before the host or feedback delays it to the next cycle.
        // If the holder is already due, its reader saw this same final state.
        if (attempt.reader && attempt.holder) {
            const auto returned = hgraph::NodeView{*attempt.reader}.input(now).indexed_child_at(0);
            const auto held = hgraph::NodeView{*attempt.holder}.output(now);
            attempt.end = EndedEndpoint{};
            const void* inside = part->view().data();
            // Gives the holder, which runs after this host, the settled designation.
            // `published` is whether the part moved it in this pass, which ticks.
            const auto hold = [&](Settled settled, bool published) {
                attempt.end = std::move(settled.end);
                if (!attempt.designation || !(*attempt.designation == settled.reference)) {
                    attempt.end.silent = !published && names_silent(settled.reference, now);
                    attempt.designation = std::move(settled.reference);
                    const hgraph::NodeView holder{*attempt.holder};
                    holder.graph().schedule_node(holder.node_index(), now);
                }
            };
            if (attempt.unmatched_at == now &&
                (!returned.valid() ||
                 names_nothing(returned.value().checked_as<hgraph::TimeSeriesReference>(), inside, now))) {
                // ERR-8.5, CTRL-6: the switch left its branch and then failed, so
                // nothing took the place of the result. `.value` goes on with
                // what the part designated before.
                if (attempt.designated) {
                    auto last = settle(*attempt.designation, inside, now);
                    if (!last.end.outside) {
                        last = *attempt.settled;
                    }
                    last.end = keeping_values(std::move(last.end));
                    hold(std::move(last), false);
                }
            } else if (returned.valid()) {
                // ERR-8.5: a withdrawal must clear the copy (END-4). Losing a
                // local target at teardown must leave the copy intact.
                const auto value = returned.value();
                auto last = settle(value.checked_as<hgraph::TimeSeriesReference>(), inside, now);
                if (returned.modified()) {
                    hgraph::forward_delta(held, returned);
                    attempt.designated = true;
                }
                // An attempt that fails before it returned a designation has none
                // to hold.
                if (attempt.designated) {
                    hold(std::move(last), returned.modified());
                } else {
                    attempt.end = std::move(last.end);
                }
            } else if (attempt.designated) {
                // A withdrawal in that pass stands too (END-4).
                attempt.designated = false;
                attempt.designation.reset();
                if (held.valid()) {
                    static_cast<void>(held.begin_mutation(now).invalidate());
                }
            }
        }
        attempt.reader.reset();
        if (run) {
            // The evaluation failure is caught. A stop failure now
            // starts a separate, escaping operation (ERR-17).
            run->forget_raises();
        }
        try {
            part->view().stop();
        } catch (...) {
            if (run && !run->escaping) {
                run->escaping = std::current_exception();
            }
            throw;
        }
        if (!attempt.initial && run && attempt.choice) {
            // The host is evaluated for the choice in it to be.
            const hgraph::NodeView choice{*attempt.choice};
            run->retire(choice.graph().as_nested().parent_node());
            run->retire(choice);
        }
    }
}

constexpr const char* result_name = capture_result_name;

/// ERR-8.5: bring `held` in step with `observed`, the endpoint of a part that
/// ended as `end` says. One outside the part goes on, and is not sampled where the
/// failing pass only binds it again (`silent`). One of the part's own
/// counts only in the `failing` pass, whose writes and withdrawals stand
/// (ERR-8.1, END-4). After it, that endpoint is gone and `held` stays.
void follow_ended(const hgraph::TSOutputView& held, const hgraph::TSInputView& observed,
                  const EndedEndpoint& end, bool failing) {
    if (!end.parts.empty()) {
        for (std::size_t i = 0; i < end.parts.size(); ++i) {
            follow_ended(held.indexed_child_at(i), observed.indexed_child_at(i), end.parts[i], failing);
        }
        return;
    }
    if (failing ? end.silent && observed.valid() : !end.outside) {
        return;
    }
    if (observed.valid() ? observed.modified() : (end.outside || !end.valued)) {
        keyed_detail::forward_map_entry(held, observed);
    } else if (end.outside && keyed_detail::holds_dictionary(*observed.schema())) {
        // SET-1: a map member can enter without publishing.
        keyed_detail::forward_silent_keys(held, observed);
    }
}

/// A switch withdraws its old result when the next branch is empty
/// (CTRL-13). ERR-8 instead keeps each field until it has a replacement.
/// Use the same whole-sample and subsequent delta operations as a map
/// member, including dictionary key removal and window history.
struct CaptureResult {
    bool following = false;
    // The part that `following` is of, as `Attempt::number` counts them.
    i64 attempt = 0;
    // A successor that fails before publishing leaves this observation intact.
    EndedEndpoint end;
    // The part held a value as this started, which is still to be published.
    bool starting = false;

    /// CTRL-2, CTRL-13: a call that gives an argument straight back holds its
    /// value at once in a graph that starts during the run, and hgraph binds it
    /// with no tick. No node of the part publishes that value, so sample it.
    /// Nothing has a value yet as the run itself starts (CRUN-1).
    static void start(const hgraph::NodeView& node, hgraph::DateTime now) {
        auto& state = *static_cast<CaptureResult*>(node.runtime_cache());
        state = CaptureResult{};
        const auto source = node.input(now).indexed_child_at(0);
        if (source.schema()->kind == hgraph::TSTypeKind::TSB && source.indexed_child_at(0).valid()) {
            state.starting = true;
            node.graph().schedule_node(node.node_index(), now);
        }
    }

    static void publish_error(const hgraph::TSOutputView& output, const hgraph::TSInputView& source,
                              const hgraph::TSInputView& key, hgraph::DateTime now) {
        auto& attempt = Attempt::of(key.bound_output().owner_node());
        // ERR-4: a capture owns its event until its public output ticks,
        // even if another sibling has already failed in the same cycle.
        auto event = std::exchange(attempt.replacement, std::nullopt);
        const hgraph::Value value{event ? std::move(*event)
                                        : error::from_sdk(source.value().checked_as<hgraph::CanonicalError>())};
        static_cast<void>(output.begin_mutation(now).copy_value_from(value.view()));
    }

    static void evaluate(const hgraph::NodeView& node, hgraph::DateTime now) {
        auto& state = *static_cast<CaptureResult*>(node.runtime_cache());
        const bool starting = std::exchange(state.starting, false);
        const auto inputs = node.input(now);
        const auto key = inputs.indexed_child_at(1);
        const auto selector = key.bound_output().owner_node();
        auto& attempt = Attempt::of(selector);
        // A stopped host can still wake. Only the endpoint held outside
        // the part can supply a change after its last cycle (ERR-8.5).
        const bool stopped = attempt.ended && attempt.ended_at != now;
        const auto source = inputs.indexed_child_at(attempt.initial ? 0 : 2);
        const auto output = node.output(now);
        if (output.schema()->kind == hgraph::TSTypeKind::TS) {
            if (!stopped && source.valid() && source.modified()) {
                publish_error(output, source, key, now);
            }
            return;
        }
        settle_again(attempt, now);
        const auto failure = source.indexed_child_at(1);
        const bool failed = !stopped && failure.valid() && failure.modified();
        if (failed) {
            publish_error(output.indexed_child_at(1), failure, key, now);
        }
        if (std::exchange(state.attempt, attempt.number) != attempt.number) {
            state.following = false;
        }
        const auto value = source.indexed_child_at(0);
        const auto held = output.indexed_child_at(0);
        // ERR-8.5, CTRL-13: after failure, follow the held endpoint
        // until a successor publishes. Prefer the host's own sample when
        // both routes tick, including in the cycle of the failure.
        const bool waiting = !attempt.initial && !state.following;
        const bool publishing = value.valid() && (starting || value.modified());
        if (failed && (!waiting || publishing)) {
            state.end = attempt.end;
        }
        if (stopped || (attempt.holder && (failed || waiting) && !publishing)) {
            if (attempt.holder) {
                const auto observed = inputs.indexed_child_at(inputs.schema()->field_count() - 2);
                follow_ended(held, observed, state.end, failed && !waiting);
            }
            state.following = false;
            return;
        }
        if (value.valid() && !value.modified() && starting) {
            keyed_detail::publish_map_entry(held, value);
            state.following = true;
        } else if (value.valid() && value.modified()) {
            if (value.schema()->kind == hgraph::TSTypeKind::TS ||
                value.schema()->kind == hgraph::TSTypeKind::REF) {
                hglrt::detail::forward_change(held, value);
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

// ERR-8: the fixed host takes the selector first, and the switch the choice,
// which takes it first. Check the type before accessing the private cache.
hgraph::NodeView find_selector(const hgraph::GraphView& live, hgraph::DateTime now) {
    if (live.parent_kind() != hgraph::GraphParentKind::Nested) {
        return {};
    }
    const auto host = live.as_nested().parent_node();
    const auto inputs = host.input(now);
    if (!inputs.schema() || inputs.schema()->kind != hgraph::TSTypeKind::TSB ||
        inputs.schema()->field_count() == 0) {
        return {};
    }
    const auto named = [](const hgraph::NodeView& node, std::string_view name) {
        return node.valid() && node.schema() && node.schema()->display_name &&
               std::string_view{node.schema()->display_name} == name;
    };
    auto selector = selector_read(host, now);
    if (named(selector, choice_name)) {
        selector = selector_read(selector, now);
    }
    if (!named(selector, selector_name)) {
        return {};
    }
    return selector;
}

hgraph::NodeView selector_of(const hgraph::GraphView& live, hgraph::DateTime now) {
    auto selector = find_selector(live, now);
    if (!selector.valid()) {
        throw std::logic_error("capture host has no lifetime selector");
    }
    return selector;
}

/// CTRL-2: whether a branch selected in this cycle holds `host`, the fixed host
/// of a first attempt: the switch has sampled a held input of it. An input made
/// in the branch itself has no value yet as the branch starts.
bool host_sampled(const hgraph::NodeView& host, hgraph::DateTime now) {
    const auto inputs = host.input(now);
    // The first input is the selector of the attempt.
    for (std::size_t i = 1; i < inputs.schema()->field_count(); ++i) {
        const auto input = inputs.indexed_child_at(i);
        // A designation is no value of an input (TIME-10).
        if (input.schema()->kind == hgraph::TSTypeKind::REF) {
            continue;
        }
        if (input.valid() && (input.delta_is_sampled_rebind() ||
                              (input.modified() && !input.data_view().modified(now)))) {
            return true;
        }
    }
    return false;
}

/// The attempt whose part is `graph`, a child of `parent`, or null.
Attempt* attempt_of_part(const hgraph::GraphView& graph, const hgraph::GraphView& parent, hgraph::DateTime now) {
    if (graph.node_count() == 0) {
        return nullptr;
    }
    const auto selector = find_selector(parent, now);
    if (!selector.valid()) {
        return nullptr;
    }
    auto& attempt = Attempt::of(selector);
    return attempt.part == graph.node_at(0).graph_value() ? &attempt : nullptr;
}

/// Carry the sample through inner captures started in the cycle in which the
/// outer part sampled, including branches first selected during evaluation.
const void* enclosing_sample(hgraph::GraphView graph, hgraph::DateTime now) {
    while (graph.parent_kind() == hgraph::GraphParentKind::Nested) {
        auto parent = graph.as_nested().parent_node().graph();
        const auto* attempt = attempt_of_part(graph, parent, now);
        if (attempt && attempt->sampled_at == now) {
            return graph.data();
        }
        graph = std::move(parent);
    }
    return nullptr;
}

bool produced_inside(hgraph::NodeView producer, const void* graph_data) {
    while (producer.valid()) {
        const auto graph = producer.graph();
        if (graph.data() == graph_data) {
            return true;
        }
        if (graph.parent_kind() != hgraph::GraphParentKind::Nested) {
            break;
        }
        producer = graph.as_nested().parent_node();
    }
    return false;
}

} // namespace

void note_unmatched(const hgraph::NodeView& failing, hgraph::DateTime now) {
    if (CaptureRun::active && !CaptureRun::active->needed) {
        return;
    }
    // The nearest part takes the failure (ERR-8.2).
    auto graph = failing.graph();
    while (graph.parent_kind() == hgraph::GraphParentKind::Nested) {
        auto parent = graph.as_nested().parent_node().graph();
        if (auto* attempt = attempt_of_part(graph, parent, now)) {
            if (attempt->reader &&
                is_in_selection_read(
                    failing, hgraph::NodeView{*attempt->reader}.input(now).indexed_child_at(0), now)) {
                attempt->unmatched_at = now;
            }
            return;
        }
        graph = std::move(parent);
    }
}

void returns_designation(const hgraph::NodeView& reader, hgraph::DateTime now) {
    const auto boundary = reader.graph().as_nested().parent_node();
    auto& attempt = Attempt::of(selector_of(boundary.graph(), now));
    attempt.reader = reader.pointer();
    attempt.designated = false;
}

void return_designation(const hgraph::NodeView& reader, std::optional<hgraph::TimeSeriesReference> found,
                        hgraph::DateTime now) {
    const auto boundary = reader.graph().as_nested().parent_node();
    auto& attempt = Attempt::of(selector_of(boundary.graph(), now));
    if (!found && !attempt.designated) {
        return;
    }
    attempt.designated = found.has_value();
    attempt.settled.reset();
    if (found) {
        attempt.settled = settle(*found, reader.graph().data(), now);
    }
    attempt.designation = std::move(found);
    // The holder is wired out where nothing reads the designation.
    if (attempt.holder) {
        const hgraph::NodeView holder{*attempt.holder};
        holder.graph().schedule_node(holder.node_index(), now);
    }
}

void holds_designation(const hgraph::NodeView& holder, hgraph::DateTime now) {
    Attempt::of(selector_read(holder, now)).holder = holder.pointer();
}

const std::optional<hgraph::TimeSeriesReference>& held_designation(const hgraph::NodeView& holder,
                                                                   hgraph::DateTime now) {
    return Attempt::of(selector_read(holder, now)).designation;
}

i64 attempt_number(const hgraph::NodeView& reader, hgraph::DateTime now) {
    return Attempt::of(selector_read(reader, now)).number;
}

namespace {

/// The part of a crossed argument's designation that `port` is of its value.
std::optional<hgraph::WiringPortRef> crossed_designation(const hgraph::WiringPortRef& port) {
    const auto output = [](const hgraph::WiringPortRef& source) {
        return source.is_peered_source() && source.peered_output_kind() == hgraph::GraphEdgeSourceKind::Output;
    };
    if (!output(port)) {
        return std::nullopt;
    }
    const std::vector<std::size_t> path = port.peered_path();
    for (const auto* scope = CrossedArguments::current; scope; scope = scope->outer) {
        for (const auto& [value, designation] : scope->values) {
            if (!output(value) || !output(designation) || value.peered_node() != port.peered_node()) {
                continue;
            }
            const std::vector<std::size_t> whole = value.peered_path();
            if (whole.size() > path.size() || !std::equal(whole.begin(), whole.end(), path.begin())) {
                continue;
            }
            std::vector<std::size_t> part = designation.peered_path();
            part.insert(part.end(), path.begin() + static_cast<std::ptrdiff_t>(whole.size()), path.end());
            return hgraph::WiringPortRef::peered_source(designation.peered_node(), std::move(part), port.schema);
        }
    }
    return std::nullopt;
}

/// Whether `type` is that of a node that designates an element of its first
/// input: at a live index of a fixed list (`FixedElement`) or of a growing one
/// (`SelectedElement`), or at a dictionary's key (`SelectedEntry`).
bool selects_element(const hgraph::NodeTypeMetaData& type) {
    if (!type.display_name || !type.output_schema || type.output_schema->kind != hgraph::TSTypeKind::REF) {
        return false;
    }
    const std::string_view name{type.display_name};
    return name == fixed_element_name || name == selected_element_name || name == selected_entry_name;
}

/// EXPR-7, FN-16: where `port` is of an element that a node selects from a
/// connection that has a designation apart, the same element of that one. A
/// second such node selects it, by the same index or key: one for all readers of
/// the element, as hgraph gives one node for the same inputs.
std::optional<hgraph::WiringPortRef> selected_designation(hgraph::Wiring& wiring, const hgraph::WiringPortRef& port) {
    if (!port.is_peered_source() || port.peered_output_kind() != hgraph::GraphEdgeSourceKind::Output) {
        return std::nullopt;
    }
    const auto& selector = *port.peered_node();
    const auto* schema = selector.builder.type().schema();
    if (!schema || !selects_element(*schema) || selector.inputs.size() == 0) {
        return std::nullopt;
    }
    const auto& container = selector.inputs[0].source;
    auto designation = captured_designation(wiring, container);
    if (!designation) {
        return std::nullopt;
    }
    std::vector<hgraph::WiringPortRef> inputs;
    inputs.push_back(
        hgraph::graph_wiring_detail::adapt_source_for_input(wiring, container.schema, std::move(*designation)));
    for (std::size_t i = 1; i < selector.inputs.size(); ++i) {
        inputs.push_back(selector.inputs[i].source);
    }
    struct DesignatedElement {};
    auto builder = selector.builder;
    builder.input_endpoint(hgraph::graph_wiring_detail::input_endpoint_for_sources(schema->input_schema, inputs));
    // ERR-17: with the place of the index, which a failed selection reports.
    hgraph::Value configured = selector.builder.scalars();
    const hgraph::WiringPortRef element = hgraph::graph_wiring_detail::add_concrete_node(
        wiring, typeid(DesignatedElement), std::move(builder), inputs, std::move(configured));
    return hgraph::WiringPortRef::peered_source(element.peered_node(), port.peered_path(), port.schema);
}

} // namespace

std::optional<hgraph::WiringPortRef> captured_designation(hgraph::Wiring& wiring, const hgraph::WiringPortRef& port) {
    if (auto crossed = crossed_designation(port)) {
        return crossed;
    }
    if (auto selected = selected_designation(wiring, port)) {
        return selected;
    }
    const auto named = [](const hgraph::WiringPortRef& source, std::string_view name) {
        if (!source.is_peered_source() || source.peered_output_kind() != hgraph::GraphEdgeSourceKind::Output) {
            return false;
        }
        const auto* schema = source.peered_node()->builder.type().schema();
        return schema && schema->display_name && std::string_view{schema->display_name} == name;
    };
    if (!named(port, result_name)) {
        return std::nullopt;
    }
    // The value is the first field of the boundary. The error has none.
    std::vector<std::size_t> path;
    for (const std::size_t child : port.peered_path()) {
        path.push_back(child);
    }
    if (path.empty() || path.front() != 0) {
        return std::nullopt;
    }
    path.erase(path.begin());
    const auto& inputs = port.peered_node()->inputs;
    const auto& last = inputs[inputs.size() - 1].source;
    if (!named(last, capture_designation_name)) {
        return std::nullopt;
    }
    return hgraph::WiringPortRef::peered_source(last.peered_node(), std::move(path), port.schema);
}

bool designates_reference(hgraph::Wiring& wiring, const hgraph::WiringPortRef& port) {
    if (!port.is_peered_source() || port.peered_output_kind() != hgraph::GraphEdgeSourceKind::Output) {
        return false;
    }
    if (captured_designation(wiring, port)) {
        return true;
    }
    const auto* type = port.peered_node()->builder.type().schema();
    if (!type || (type->display_name && std::string_view{type->display_name} == result_name)) {
        return false;
    }
    // CTRL-13: a selection moves between the connections of its branches.
    if (has_own_ticks(port)) {
        return true;
    }
    const auto* schema = type->output_schema;
    for (const std::size_t child : port.peered_path()) {
        if (schema->kind == hgraph::TSTypeKind::TSB) {
            schema = schema->fields()[child].type;
        } else if (schema->kind == hgraph::TSTypeKind::TSL) {
            schema = schema->element_ts();
        } else {
            break;
        }
    }
    return schema->kind == hgraph::TSTypeKind::REF;
}

void CapturePart::start(hgraph::NodeView node, hgraph::DateTime now) {
    const auto boundary = node.graph().as_nested().parent_node();
    auto& attempt = Attempt::of(selector_of(boundary.graph(), now));
    attempt.part = node.graph_value();
    // CTRL-2: the graph whose start samples what comes from outside it: the
    // selected branch that holds a first attempt, or an outer part. Both can
    // start in one cycle, and the branch, which is the inner one, samples
    // what the outer part makes outside it. What a node inside the graph
    // publishes stays a publication of its own.
    const void* started = nullptr;
    if (attempt.initial) {
        const auto host = boundary.graph().as_nested().parent_node();
        started = host_sampled(host, now) ? host.graph().data() : enclosing_sample(boundary.graph(), now);
        if (!started) {
            return;
        }
    }
    attempt.sampled_at = now;

    // CTRL-2: the switch samples the host inputs. The boundary binds the
    // actual consumers silently before starting the part, so sample their
    // own routes. The SDK schedules active boundary consumers after start.
    const auto nested = boundary.as<hgraph::SingleNestedGraphNodeView>();
    const auto inputs = boundary.input(now);
    const auto part = node.graph();
    const auto* designation = hgraph::schema_descriptor<CaptureReference>::ts_meta();
    for (const auto& binding : nested.context().spec.input_bindings) {
        auto target = hgraph::walk_ts_path(part.node_at(binding.target.node).input(now), binding.target.path);
        if (!target.valid() || target.is_reference() || target.schema() == designation) {
            continue;
        }
        if (started && produced_inside(
                hgraph::resolve_forwarding_source(target.bound_output().borrowed_ref()).owner_node(), started)) {
            continue;
        }
        // A sampled bind to the same keyed route can be a no-op. Detach
        // the fresh, silent route first, then rebuild its declared view
        // from the host since that view may be owned by the old binding.
        target.borrowed_ref(hgraph::MIN_DT).unbind_output();
        auto source = hgraph::walk_source_to_output(inputs.borrowed_ref(), binding.source_path);
        source = hgraph::detail::declared_source_view(target, std::move(source), binding.source_view_schema);
        hgraph::bind_sampled_input_to_source(std::move(target), source, now);
    }
}

void EndCapture::eval(hgraph::In<"failure", hgraph::TS<hgraph::CanonicalError>> failure, hgraph::NodeView node,
                      hgraph::DateTime now) {
    if (!failure.modified()) {
        return;
    }
    const auto selector = selector_of(node.graph(), now);
    auto* part = Attempt::of(selector).part;
    // The old initial host can still wake when its inputs change. It
    // must never end a successor now running in the switch (ERR-8.3).
    if (part && part->view().as_nested().parent_node().graph_value() == node.graph_value()) {
        finish(selector, error::from_sdk(checked_whole(failure)), now);
    }
}

/// Cached compute nodes accept invalid inputs and observe every input. One
/// with no `inputs` is a source.
template <class State>
static hgraph::NodeTypeDescriptor cached_compute(const char* name,
                                                  const hgraph::TSValueTypeMetaData* inputs,
                                                  const hgraph::TSValueTypeMetaData* output,
                                                  std::size_t count) {
    hgraph::NodeTypeMetaData schema;
    schema.display_name = name;
    schema.node_kind = inputs ? hgraph::NodeKind::Compute : hgraph::NodeKind::PullSource;
    schema.input_schema = inputs;
    schema.output_schema = output;
    if (inputs) {
        std::vector<std::size_t> active;
        for (std::size_t i = 0; i < count; ++i) {
            active.push_back(i);
        }
        schema.active_inputs = std::move(active);
        schema.valid_inputs = std::vector<std::size_t>{};
    }
    const std::array cache{hgraph::NodeStorageField{
        .name = hgraph::node_runtime_cache_field,
        .plan = &hgraph::MemoryUtils::plan_for<State>(),
    }};
    hgraph::NodeTypeDescriptor descriptor;
    descriptor.storage_plan = &hgraph::node_storage_plan_for(schema, cache);
    descriptor.schema = std::move(schema);
    descriptor.callbacks.start = &State::start;
    descriptor.callbacks.evaluate = &State::evaluate;
    return descriptor;
}

/// Evaluates a captured part as hgraph's `try_except_node` does, but for an
/// exception that carries no failure: that one is the host's (ERR-1), so it
/// goes on as it is. hgraph's node would publish it as an error, and drop the
/// exception that tells the two apart.
static bool evaluate_part(const void*, const hgraph::NodeView& view, hgraph::DateTime now) {
    if (!view.started()) {
        return true;
    }
    const auto nested = view.as<hgraph::SingleNestedGraphNodeView>();
    // ERR-8: EndCapture stops only the part. The initial host can still
    // wake on the same input tick that starts its successor in the switch.
    if (!nested.child_graph().started()) {
        return true;
    }
    const auto interrupting = failures_interrupting_evaluation();
    bool completed = true;
    try {
        completed = hgraph::single_nested_graph_evaluate(view, now);
    } catch (const std::exception& cause) {
        if (!carried_error(cause)) {
            throw;
        }
        const auto failed = hgraph::raising_node(nested.child_graph().failed_node(), now);
        auto failure = hgraph::canonicalize_failure(failed.valid() ? failed : view, now, "evaluate", cause);
        // ERR-8: "Start/stop failures escape".
        const auto phase = hgraph::execution_failure_phase(cause);
        if (phase != hgraph::FailurePhase::Evaluate) {
            throw hgraph::ExecutionFailure{failure, phase};
        }
        const auto output = view.output(now);
        const auto target =
            output.schema()->kind == hgraph::TSTypeKind::TSB ? output.indexed_child_at(1) : output.borrowed_ref();
        const hgraph::ValueView published{target.value().binding(), &failure};
        static_cast<void>(target.begin_mutation(now).copy_value_from(published));
        nested.child_graph().finish_failed_evaluation();
        exclude_captured_evaluation(interrupting);
    }
    hgraph::single_nested_graph_propagate_schedule(nested);
    return completed;
}

/// `built`, a node of hgraph's `try_except_`, with `evaluate_part` in the place
/// of its evaluator and all else as hgraph set it.
static hgraph::NodeBuilder with_part_evaluator(const hgraph::NodeBuilder& built) {
    const auto type = built.type();
    hgraph::NodeTypeDescriptor descriptor;
    descriptor.schema = *type.schema();
    descriptor.storage_plan = &type.checked_plan();
    // A type does not give its callbacks back. These are a nested graph's own.
    descriptor.callbacks.start = &hgraph::single_nested_graph_start;
    descriptor.callbacks.stop = &hgraph::single_nested_graph_stop;
    descriptor.ops = type.ops_ref();
    descriptor.ops.evaluate_impl = &evaluate_part;
    // hgraph adds the fields that every node has. The child is this one's own.
    if (const auto* debug = type.record()->debug) {
        for (const auto& field : std::span{debug->fields, debug->field_count}) {
            if (field.name && std::string_view{field.name} == "child_graph") {
                descriptor.debug_fields.push_back(field);
            }
        }
    }
    return hgraph::NodeBuilder::from_descriptor(std::move(descriptor), built.input_endpoint());
}

hgraph::WiringPortRef capture_boundary(hgraph::Wiring& wiring, std::span<const hgraph::WiringPortRef> inputs,
                                       hgraph::CompiledSubGraph part) {
    namespace wired = hgraph::subgraph_wiring_detail;
    std::vector<hgraph::WiringPortRef> sources;
    for (std::size_t i = 0; i < inputs.size(); ++i) {
        sources.push_back(
            hgraph::graph_wiring_detail::adapt_source_for_input(wiring, part.input_schemas.at(i), inputs[i]));
    }
    auto plan = wired::bind_subgraph_inputs(wiring, std::move(sources), std::move(part));
    const auto* output = wired::try_except_output_schema(plan.compiled, capture_options);
    const auto built = wired::make_try_except_builder(plan, output, capture_options, "try_except");
    struct CapturedPart {};
    return wiring.add_unique_node(typeid(CapturedPart), with_part_evaluator(built), plan.inputs, hgraph::Value{});
}

hgraph::WiringPortRef capture_host_node(hgraph::Wiring& wiring, const char* name, hgraph::CompiledSubGraph graph,
                                        std::vector<hgraph::WiringPortRef> inputs) {
    namespace wired = hgraph::subgraph_wiring_detail;
    auto plan = wired::bind_subgraph_inputs(wiring, std::move(inputs), std::move(graph));
    hgraph::NodeTypeMetaData schema;
    schema.display_name = name;
    schema.input_schema = plan.input_schema;
    schema.output_schema = plan.compiled.output_schema;
    hgraph::SingleNestedGraphNodeSpec spec;
    spec.graph_builder = std::move(plan.compiled.graph_builder);
    spec.input_bindings = std::move(plan.compiled.input_bindings);
    spec.output_binding = std::move(plan.compiled.output_binding);
    auto builder = hgraph::single_nested_graph_node(std::move(schema), std::move(spec));
    builder.input_endpoint(hgraph::graph_wiring_detail::input_endpoint_for_sources(plan.input_schema, plan.inputs));
    // TIME-2: the selector is no step before the host. In a child graph, whose
    // inputs have no producer, an edge that ranks would put the host after one.
    std::vector<hgraph::WiringInputRef> sources;
    sources.reserve(plan.inputs.size());
    for (auto& input : plan.inputs) {
        sources.push_back({.source = std::move(input), .rank_dependency = !sources.empty()});
    }
    struct CaptureHost {};
    return wiring.add_unique_node(typeid(CaptureHost), std::move(builder),
                                  std::span<const hgraph::WiringInputRef>{sources}, hgraph::Value{});
}

hgraph::Port<CaptureKey> capture_attempt(hgraph::Wiring& wiring) {
    if (CaptureRun::active) {
        CaptureRun::active->needed = true;
    }
    auto builder = hgraph::NodeBuilder::from_descriptor(cached_compute<Attempt>(
        selector_name, nullptr, hgraph::schema_descriptor<CaptureKey>::ts_meta(), 0));
    return hgraph::Port<CaptureKey>{wiring, wiring.add_unique_node(
        typeid(Attempt), std::move(builder), std::span<const hgraph::WiringPortRef>{}, hgraph::Value{})};
}

hgraph::Port<CaptureKey> capture_key(hgraph::Wiring& wiring, const hgraph::Port<CaptureKey>& attempt,
                                     const hgraph::Port<CaptureKey>& ticks) {
    const std::array inputs{attempt.erased(), ticks.erased()};
    auto& types = hgraph::TypeRegistry::instance();
    auto builder = hgraph::NodeBuilder::from_descriptor(cached_compute<AttemptChoice>(
        choice_name, types.un_named_tsb({{"attempt", inputs[0].schema}, {"ticks", inputs[1].schema}}),
        inputs[1].schema, inputs.size()));
    builder.input_endpoint(hgraph::graph_wiring_detail::input_endpoint_for_sources(
        builder.type().schema()->input_schema, inputs));
    return hgraph::Port<CaptureKey>{wiring, wiring.add_unique_node(
        typeid(AttemptChoice), std::move(builder), inputs, hgraph::Value{})};
}

hgraph::WiringPortRef capture_result(hgraph::Wiring& wiring, hgraph::WiringPortRef initial,
                                     hgraph::WiringPortRef branch, const hgraph::Port<CaptureKey>& key,
                                     const hgraph::WiringPortRef* moved,
                                     const hgraph::TSValueTypeMetaData* output,
                                     const CaptureReferencePorts* references) {
    std::vector<hgraph::WiringPortRef> inputs{std::move(initial), key.erased(), std::move(branch)};
    auto& types = hgraph::TypeRegistry::instance();
    const auto* schema = types.un_named_tsb({{"initial", inputs[0].schema}, {"key", inputs[1].schema},
                                             {"branch", inputs[2].schema}});
    if (moved) {
        inputs.push_back(*moved);
        schema = types.un_named_tsb({{"initial", inputs[0].schema}, {"key", inputs[1].schema},
                                     {"branch", inputs[2].schema}, {"keys", inputs[3].schema}});
    }
    if (references) {
        // ERR-8.5: observe the endpoint in the enclosing graph. Keep the
        // raw REF last for `ref` readers (captured_designation).
        const auto* value = output->fields()[0].type;
        inputs.push_back(hgraph::graph_wiring_detail::adapt_source_for_input(wiring, value, references->observed));
        inputs.push_back(references->designation);
        schema = moved ? types.un_named_tsb({{"initial", inputs[0].schema}, {"key", inputs[1].schema},
                                             {"branch", inputs[2].schema}, {"keys", inputs[3].schema},
                                             {"observed", value}, {"designation", inputs[5].schema}})
                       : types.un_named_tsb({{"initial", inputs[0].schema}, {"key", inputs[1].schema},
                                             {"branch", inputs[2].schema}, {"observed", value},
                                             {"designation", inputs[4].schema}});
    }
    const auto active = inputs.size() - (references ? 1 : 0);
    auto descriptor = cached_compute<CaptureResult>(result_name, schema, output, active);
    auto builder = hgraph::NodeBuilder::from_descriptor(std::move(descriptor));
    builder.input_endpoint(hgraph::graph_wiring_detail::input_endpoint_for_sources(schema, inputs));
    return hgraph::graph_wiring_detail::add_concrete_node(
        wiring, typeid(CaptureResult), std::move(builder), inputs, hgraph::Value{});
}

const hgraph::WiringInstance* capture_host(const hgraph::WiringInstance* result, bool successor) {
    const auto* schema = result ? result->builder.type().schema() : nullptr;
    if (schema && schema->display_name && std::string_view{schema->display_name} == result_name) {
        return result->inputs[successor ? 2 : 0].source.peered_node();
    }
    return result;
}

} // namespace hglrt::detail
