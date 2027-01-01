// The calls on a round of a dispatch (GEN-39g).
//
// A candidate may call its own dispatch again on a part of its selector: an
// option on an option. Which graph that starts is known only when the value
// comes, and it may be the graph that is being wired. hgraph's `switch_` takes a
// branch that is made as it is chosen. So wiring lays out each graph that the
// calls of a round can choose once, before the run, in a table that the call into
// the round opens, and a `switch_` takes its branch from the table as it is chosen:
//
//     auto round_ = hglrt::Round::into(256);       // a call that leads into a round
//     auto round_ = hglrt::Round::on();            // a call on it
//     branches_.push_back(round_.branch<branch_00_>(0, "m::worth m::option", where, depth));
//     round_.lay_out(wiring_);
//
// The layouts are wired one after another and not one inside another: a call on
// the round only says which it needs. So the bound on their number is the only one,
// however large a layout is.
//
// Every call of a round gives a layout the same connections, each with one source
// of its own (`designated`, `whole_input`, `signal_source`), as one layout serves
// them all. A client of a service in a layout takes none: it has the run's object
// of the instance (services.h). The call into the round names those clients, as the
// call of any child that holds one does.
#pragma once

#include <hglrt/boundary.h>
#include <hglrt/collections.h>
#include <hglrt/continuation.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <any>
#include <cstddef>
#include <functional>
#include <initializer_list>
#include <memory>
#include <optional>
#include <set>
#include <source_location>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

namespace hglrt::services::detail {
struct Chosen;
}

namespace hglrt {

namespace detail {

struct CaptureWiring;

/// Ticks as `signal` does, and has a value while that has one.
struct SignalTicks {
    static constexpr auto name = "hgl.signal_ticks";

    static void eval(hgraph::In<"signal", hgraph::SIGNAL, hgraph::InputValidity::Unchecked> signal,
                     hgraph::DateTime now, hgraph::Out<hgraph::TS<hgraph::DateTime>> out) {
        if (fn_modified(signal)) {
            out.set(now);
        } else if (!fn_valid(signal) && out.valid()) {
            fn_invalidate(out);
        }
    }
};

/// GEN-39g.6: "wiring lays out all that this call and those on the round can
/// choose, a block among it, once for each set of generic arguments, ordinary
/// arguments and functions that they give". The table of one call into a round.
class Layouts : public std::enable_shared_from_this<Layouts> {
  public:
    /// Whether two sets of ordinary values of one implementation are the same.
    using Same = bool (*)(const std::any&, const std::any&);
    /// Wires a layout as a child of the graph given.
    using Make = std::function<hgraph::CompiledSubGraph(hgraph::Wiring&)>;

    /// An empty table that holds at most `bound` layouts.
    explicit Layouts(std::size_t bound) : bound_(bound) {}

    /// The number of the layout of `arm` for `values`. The first call to ask for
    /// it adds it, and `lay_out` then makes it with `make`. Fails with
    /// `graph.instance_limit`, raised at `where`, for one more than the bound.
    std::size_t refer(std::string_view arm, std::any values, Same same, Make make, std::source_location where);

    /// Makes each layout that is not made yet, as a child of `wiring`, and those
    /// that these ask for. No layout sees what stands around the call. The graphs
    /// around are told of the clients and the feeds in the layouts, also where they
    /// are wired again and nothing is left to make.
    void lay_out(hgraph::Wiring& wiring);

    /// ERR-8, SVC-4: has each captured part between a layout and a call in it watch
    /// the feeds among `services` that the layouts `chosen` by the call read, or
    /// those that these choose in turn. Which do is known once all are made: an
    /// ordinary value may leave a feed out of each (CTRL-15).
    void watch(std::initializer_list<std::string_view> services, const std::vector<std::size_t>& chosen);

    /// The graph of the layout `number`, once it is laid out.
    [[nodiscard]] const hgraph::CompiledSubGraph& graph(std::size_t number) const;

    /// How many there are.
    [[nodiscard]] std::size_t size() const noexcept { return laid_.size(); }

    /// The table whose layout is being wired on this thread. Fails outside one.
    [[nodiscard]] static std::shared_ptr<Layouts> current();

  private:
    struct Layout {
        std::string arm;
        std::any values;
        Make make;
        std::optional<hgraph::CompiledSubGraph> graph;
        /// The services that it has a client of, and the layouts its calls choose.
        std::set<std::string, std::less<>> clients{};
        std::set<std::size_t> chooses{};
    };
    /// A feed that a captured part watches where a layout it can start reads it.
    struct Watched {
        std::string feed;
        std::vector<std::size_t> chosen;
        std::shared_ptr<services::detail::Chosen> read;
    };

    /// Whether one of `chosen`, or a layout that these choose in turn, has a client
    /// of `service`.
    [[nodiscard]] bool reads(std::vector<std::size_t> chosen, std::string_view service) const;

    std::size_t bound_;
    std::vector<Layout> laid_{};
    std::size_t made_ = 0;
    /// The innermost captured part around the call that lays them out.
    const CaptureWiring* around_ = nullptr;
    /// The layout being made.
    std::optional<std::size_t> making_{};
    std::vector<Watched> watched_{};
    /// Tells the graphs around what the layouts told them as they were made.
    std::function<void()> again_{};
};

/// The value that a configuration holds (FN-1).
template <class T>
const T& configuration_value(const T& given) {
    return given;
}
template <class T, class Comparison>
const T& configuration_value(const configured<T, Comparison>& given) {
    return given.held;
}

/// Whether two calls give a layout the same ordinary values: ones that no graph
/// can tell apart, the sign of a zero among it. A NaN is itself, so a call that
/// gives one on adds nothing to lay out.
template <class... A>
bool same_values(const std::any& left, const std::any& right) {
    using Values = std::tuple<A...>;
    const auto* const a = std::any_cast<Values>(&left);
    const auto* const b = std::any_cast<Values>(&right);
    if (a == nullptr || b == nullptr) {
        return false;
    }
    return [&]<std::size_t... I>(std::index_sequence<I...>) {
        return (same_identity(configuration_value(std::get<I>(*a)), configuration_value(std::get<I>(*b))) && ...);
    }(std::index_sequence_for<A...>{});
}

} // namespace detail

/// TYPE-12: `signal` with one source. What a `signal` is given may be made of
/// separate connections, `[bid, ask]`, whose ticks it has.
inline hgraph::Port<hgraph::SIGNAL> signal_source(hgraph::Wiring& wiring, const hgraph::Port<hgraph::SIGNAL>& signal) {
    if (!signal.erased().is_structural_source()) {
        return signal;
    }
    return hgraph::Port<hgraph::SIGNAL>{wiring, shared_node<detail::SignalTicks>(wiring, signal).erased()};
}

/// The table that one call of a dispatch takes its branches from.
class Round {
  public:
    /// A call that leads into a round from outside it: it opens a table of its own,
    /// for at most `bound` layouts, and so shares none with another call. A branch
    /// of a returning `if` that is wired again has the table of the first time.
    [[nodiscard]] static Round into(std::size_t bound);

    /// A call on a round: it has the table of the layout that it is wired in.
    [[nodiscard]] static Round on() { return Round{detail::Layouts::current()}; }

    /// The branch of the implementation `number`, whose graph is the layout of
    /// `arm` for `values`, the configuration of `G`. `arm` names the implementation
    /// with its generic arguments and functions, alike at every call. `G` has a
    /// source of its own for its result, as one of a boundary input is none of the
    /// branch's.
    template <class G, class... A>
    [[nodiscard]] hgraph::SwitchBranchGraph branch(i64 number, std::string_view arm, std::source_location where,
                                                   const A&... values) const {
        std::tuple<A...> held{values...};
        const std::size_t layout = layouts_->refer(
            arm, std::any{held}, &detail::same_values<A...>,
            [held](hgraph::Wiring& wiring) {
                // FN-3, GEN-39g.6: each layout has its own boundary slots and call table.
                return std::apply([&](const A&... value) { return compile_child<G>(wiring, {}, value...); },
                                  held);
            },
            where);
        chosen_.push_back(layout);
        hgraph::SwitchBranchGraph made;
        made.key = hgraph::Value{hgraph::Int{number}};
        made.boundary = hgraph::boundary_of<G>();
        // The result stays the branch's, whatever kind of node gives it.
        made.boundary.preserve_terminal = made.boundary.output_schema != nullptr;
        // hgraph keeps what a node is built with until the process ends, so that
        // this and the graphs of the table name one another costs nothing more.
        made.compose = [layouts = layouts_, layout](hgraph::Wiring&) -> hgraph::CompiledSubGraph {
            return layouts->graph(layout);
        };
        made.checkpoint_signature = std::string{arm};
        return made;
    }

    /// ERR-8, SVC-4: says that what this call chooses is written with a client of
    /// each of `services`, for the captured parts that the call stands in. They watch
    /// the feeds that its branches, given before this, turn out to read.
    void reads(std::initializer_list<std::string_view> services) const {
        if (!enters_) {
            layouts_->watch(services, chosen_);
        }
    }

    /// Lays out what the calls of the round can choose, where this one leads into
    /// it. A call on the round leaves that to the one that led into it.
    void lay_out(hgraph::Wiring& wiring) const {
        if (enters_) {
            layouts_->lay_out(wiring);
        }
    }

  private:
    explicit Round(std::shared_ptr<detail::Layouts> layouts, bool enters = false)
        : layouts_(std::move(layouts)), enters_(enters) {}

    std::shared_ptr<detail::Layouts> layouts_;
    bool enters_;
    /// The layouts of the branches given so far.
    mutable std::vector<std::size_t> chosen_{};
};

} // namespace hglrt
