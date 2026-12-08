// What a graph's `if` and `switch` over a connection need beside hgraph's
// `compiled::switch_` (CTRL-2, CTRL-3, CTRL-6, CTRL-13 to CTRL-15): the
// branch that never ticks, which an `if` with no `else` selects, and the
// branch that fails, which a `switch` with no `default` selects where no
// case has the selector's value.
//
// The compiler writes each branch of an `if` or a `switch` over a connection
// as a child graph, compiled with hgraph's `compile_subgraph`, and wires
// them with hgraph's `compiled::switch_` (`<hgraph/types/generated.h>`): it
// starts the branch a key selects, stops the one before, and keeps the
// branch while the key is published again as it was. The helpers below give
// branches their never-ticking and unmatched forms, and a deferred child's
// result a child-owned terminal where hgraph requires one (FN-9).
#pragma once

#include <hglrt/failure.h>
#include <hglrt/structs.h>
#include <hglrt/value_text.h>

#include <hgraph/types/generated.h>
#include <hgraph/types/time_series/ts_delta.h>

#include <string>
#include <type_traits>

namespace hglrt {

/// CTRL-4: retain a selected binding's reference when a child bundles it
/// with its siblings. hgraph adapts structural sources and paths through
/// reference outputs before the structural terminal takes their designations.
template <class S>
hgraph::Port<hgraph::REF<S>> selection_reference(const hgraph::Port<S>& source) {
    auto& wiring = source.checked_wiring();
    return hgraph::Port<hgraph::REF<S>>{wiring, hgraph::graph_wiring_detail::adapt_source_for_input(
        wiring, hgraph::schema_descriptor<hgraph::REF<S>>::ts_meta(), source.erased())};
}

/// CTRL-4, CTRL-14: a selected field is an independently retargetable
/// output. Project its reference before presenting it as an HGL connection
/// so another child can return it as a complete terminal.
template <std::size_t I, class S>
auto selection_field(const hgraph::Port<S>& bundle) {
    const auto field = field_port<I>(bundle);
    return selection_reference(field).template as<typename decltype(field)::schema>();
}

// ---- A branch that never ticks (CTRL-3, CTRL-13) --------------------------

/// The node of a connection of the schema `S` that never ticks: it has no
/// input and asks for no evaluation, so it is never evaluated and its
/// output is never valid.
template <class S>
struct Never {
    static constexpr auto name = "hgl.never";

    static void eval([[maybe_unused]] hgraph::Out<S> out) {}
};

/// CTRL-3: "A consumed temporal if without else supplies a typed
/// never-ticking branch, not a default scalar." CTRL-13: "With no `else`,
/// under a temporal condition it is a connection of `T` that never ticks
/// while the condition is false". What the branch of no `else` gives: a
/// connection of `S` on `wiring` that never ticks.
template <class S>
hgraph::Port<S> never(hgraph::Wiring& wiring) {
    return hgraph::wire<Never<S>>(wiring);
}

// ---- A deferred child's owned result (FN-9) ------------------------------

namespace detail {
/// Publishes a deferred child's result from a node of its own. hgraph cannot
/// defer a child whose terminal passes a boundary input through, or one whose
/// forwarding terminal is not preserved. This node gives either result shape
/// a child-owned terminal and propagates withdrawal of its source.
template <class S>
struct SelectedChildForward {
    static constexpr auto name = "hgl.selected_child_result";

    static void eval(hgraph::In<"source", S, hgraph::InputValidity::Unchecked> source,
                     hgraph::Out<S> out) {
        const auto& output = [&]() -> const hgraph::TSOutputView& {
            if constexpr (std::is_base_of_v<hgraph::TSOutputView, hgraph::Out<S>>) {
                return out;
            } else {
                return out.base();
            }
        }();
        if (source.valid()) {
            hgraph::forward_delta(output, source.base());
        } else if (output.valid()) {
            static_cast<void>(output.begin_mutation(output.evaluation_time()).invalidate());
        }
    };
};
} // namespace detail

/// Give a selected child's `source` result a child-owned terminal (FN-9).
template <class S>
hgraph::Port<S> selected_child_result(hgraph::Wiring& wiring, hgraph::Port<S> source) {
    return hgraph::wire<detail::SelectedChildForward<S>>(wiring, source).template as<S>();
}

// ---- A selector no case has (CTRL-6) --------------------------------------

namespace detail {
/// Fails with `switch.unmatched` for the selector `key` of a `switch` that
/// no case has (CTRL-6).
template <class K>
[[noreturn]] void unmatched(const K& key) {
    fail(codes::switch_unmatched, "no case of the `switch` has the value " + hglrt::text_of(key));
}
} // namespace detail

/// The node of the branch a `switch` with no `default` selects where no
/// case has the selector's value, in a `switch` whose branches give a
/// connection of `S`: given the selector, it fails when it is evaluated,
/// as the branch starts.
template <class K, class S>
struct Unmatched {
    static constexpr auto name = "hgl.unmatched";

    static void eval(hgraph::In<"key", hgraph::TS<K>> key, [[maybe_unused]] hgraph::Out<S> out) {
        detail::unmatched(key.value());
    }
};

/// [`Unmatched`] in a `switch` whose branches give nothing.
template <class K>
struct UnmatchedSink {
    static constexpr auto name = "hgl.unmatched";

    static void eval(hgraph::In<"key", hgraph::TS<K>> key) { detail::unmatched(key.value()); }
};

/// CTRL-6: "An unmatched selector uses default or fails." The branch a
/// `switch` over a connection with no `default` is given, whose branches
/// give a connection of `S`: it fails once it is selected, given the
/// selector `key`, and its connection never ticks.
template <class K, class S>
hgraph::Port<S> unmatched(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<K>> key) {
    return hgraph::wire<Unmatched<K, S>>(wiring, key);
}

/// [`unmatched`] in a `switch` whose branches give nothing.
template <class K>
void unmatched_sink(hgraph::Wiring& wiring, hgraph::Port<hgraph::TS<K>> key) {
    hgraph::wire<UnmatchedSink<K>>(wiring, key);
}

} // namespace hglrt
