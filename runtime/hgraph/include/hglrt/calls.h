// FN-3, FN-9. One lookup table for the calls made while wiring one graph.
// The SDK still builds each node and owns its state and lifetime.
#pragma once

#include <hglrt/any.h>
#include <hgraph/types/generated.h>

#include <algorithm>
#include <any>
#include <array>
#include <cstddef>
#include <memory>
#include <span>
#include <string_view>
#include <tuple>
#include <typeindex>
#include <type_traits>
#include <unordered_map>
#include <utility>
#include <vector>

namespace hglrt {
namespace detail {
/// Adds `builder` with its input endpoint built from `inputs`, without
/// interning it against another node (CSVC-14, SVC-51, EXPR-9). Defined in
/// `composing.cpp` so this header does not bring in hgraph's full wiring front
/// end (`graph_wiring.h`).
hgraph::WiringPortRef add_unique(hgraph::Wiring& wiring, std::type_index type, hgraph::NodeBuilder builder,
                                 std::span<const hgraph::WiringPortRef> inputs, hgraph::Value scalars);

/// Wire a fresh node, with the hook's arguments in SDK signature order.
/// Services always take this path (CSVC-14).
template <class N, class... Arguments>
hgraph::WiringPortRef add(hgraph::Wiring& wiring, const Arguments&... arguments) {
    using signature = hgraph::StaticNodeSignature<N>;
    using parameters = typename signature::wire_param_types;
    std::array<hgraph::WiringPortRef, signature::input_count()> inputs;
    // A node with no scalar has no schema of them.
    const auto* schema = signature::scalar_schema();
    hgraph::Value scalars =
        schema == nullptr ? hgraph::Value{} : hgraph::graph_wiring_detail::make_concrete_scalars(wiring, schema);
    [[maybe_unused]] std::size_t next = 0;
    [[maybe_unused]] const auto assign = [&]<class Parameter>(const auto& argument) {
        if constexpr (hgraph::static_node_detail::is_input_selector<Parameter>::value) {
            inputs[next++] = hgraph::graph_wiring_detail::adapt_source_for_input(
                wiring, hgraph::static_node_detail::input_selector_traits<Parameter>::ts_meta(),
                argument.erased());
        } else {
            scalars.as_bundle().begin_mutation()[Parameter::field_name.sv()].set(argument);
        }
    };
    [&]<std::size_t... I>(std::index_sequence<I...>) {
        (assign.template operator()<std::tuple_element_t<I, parameters>>(arguments), ...);
    }(std::index_sequence_for<Arguments...>{});
    return add_unique(wiring, typeid(N), hgraph::graph_wiring_detail::build_node_builder<N>(),
                      std::span<const hgraph::WiringPortRef>{inputs}, std::move(scalars));
}

using PortRef = hgraph::WiringPortRef;

// Resolve the producer in the parent wiring. Children keep only numbers,
// including all ordered selections through enclosing children.
struct Endpoint {
    std::size_t producer{};
    std::size_t output{};
    std::vector<std::size_t> path;
    std::vector<Endpoint> parts;
    bool operator==(const Endpoint&) const = default;

    void project(std::size_t index) {
        if (parts.empty()) {
            path.push_back(index);
        } else {
            auto part = parts.at(index);
            *this = std::move(part);
        }
    }
};

inline std::size_t identity_hash(const Endpoint& endpoint) {
    auto seed = combined(endpoint.producer, endpoint.output);
    for (auto index : endpoint.path) seed = combined(seed, index);
    seed = combined(seed, endpoint.parts.size());
    for (const auto& part : endpoint.parts) seed = combined(seed, identity_hash(part));
    return seed;
}

std::size_t producer_id();

struct BoundarySlots;

// MAP-7. Only a call with a direct split gets these passive inputs.
// They never enter the HGL call key, validity checks or wake policy.
struct MapEntry {
    PortRef book;
    PortRef key;
    PortRef previous;
};

template <std::size_t I, hgraph::fixed_string Book, hgraph::fixed_string Previous>
struct StopReader {
    static constexpr auto index = I;
    using Collection = hgraph::In<Book, hgraph::TsVar<Book>, hgraph::InputActivity::Passive,
                                  hgraph::InputValidity::Unchecked>;
    using Binding = hgraph::In<Previous, hgraph::TsVar<Previous>, hgraph::InputActivity::Passive,
                               hgraph::InputValidity::Unchecked>;
};

using StopKey = hgraph::In<"hgl.stop.key", hgraph::TS<hgraph::ScalarVar<"K">>,
                           hgraph::InputActivity::Passive, hgraph::InputValidity::Unchecked>;

template <class Node, class Eval, class Stop, class Readers>
struct MapReader;

template <class Node, class... Eval, class... Stop, class... Readers>
struct MapReader<Node, void (*)(Eval...), void (*)(Stop...), std::tuple<Readers...>> : Node {
    static auto original() {
        if constexpr (requires { typename Node::signature_args; }) {
            return std::type_identity<typename Node::signature_args>{};
        } else {
            return std::type_identity<std::tuple<Eval...>>{};
        }
    }

    using signature_args = decltype(std::tuple_cat(
        std::declval<typename decltype(original())::type>(),
        std::declval<std::tuple<StopKey, typename Readers::Collection..., typename Readers::Binding...,
                                hgraph::Scalar<"hgl.stop.instance", hgraph::Int>>>()));

    static void stop(Stop... inputs, StopKey key, typename Readers::Collection... books,
                     typename Readers::Binding... previous) {
        Node::map_stop(std::move(inputs)..., std::move(key), std::move(books)..., std::move(previous)...);
    }
};

struct Connections {
    std::vector<Endpoint> inputs;
    std::unordered_map<const hgraph::WiringInstance*, std::size_t> producers;
    std::shared_ptr<BoundarySlots> slots{};
    std::unordered_map<const hgraph::WiringInstance*, Endpoint> origins{};

    std::unordered_map<std::size_t, MapEntry> entries{};

    std::size_t boundary_slot(const PortRef& port);

    Endpoint resolve(const PortRef& port) {
        Endpoint result;
        switch (port.source_kind()) {
        case PortRef::SourceKind::Peered: {
            if (auto it = origins.find(port.peered_node()); it != origins.end()) {
                result = it->second;
                for (auto index : port.peered_path()) result.project(index);
                break;
            }
            auto& id = producers[port.peered_node()];
            if (!id) id = producer_id();
            result.producer = id;
            result.output = static_cast<std::size_t>(port.peered_output_kind());
            result.path = port.peered_path();
            break;
        }
        case PortRef::SourceKind::Structural:
            for (const auto& part : port.structural_children()) result.parts.push_back(resolve(part));
            break;
        case PortRef::SourceKind::Boundary: {
            const auto slot = boundary_slot(port);
            while (inputs.size() <= slot) {
                inputs.emplace_back().producer = producer_id();
            }
            result = inputs[slot];
            for (auto index : port.boundary_path()) result.project(index);
            break;
        }
        case PortRef::SourceKind::Null:
            break;
        default:
            // A delayed source has no known producer at this point.
            result.producer = producer_id();
        }
        return result;
    }
};

// A lift's implementation type is local to its spelling. The compiler
// supplies its selected specialization and the slot of each argument.
struct Binding {
    std::any value;
    std::size_t hash;
    bool (*equal)(const std::any&, const std::any&);

    template <class T>
    explicit Binding(const T& arg)
        : value(arg), hash(identity_hash(arg)), equal([](const std::any& a, const std::any& b) {
              return identical(std::any_cast<const T&>(a), std::any_cast<const T&>(b));
          }) {}

    bool operator==(const Binding& other) const {
        return value.type() == other.value.type() && equal(value, other.value);
    }
};

struct CallKey {
    std::type_index type;
    std::string_view lift;
    std::vector<Binding> bindings;
    bool operator==(const CallKey&) const = default;
};

struct CallHash {
    std::size_t operator()(const CallKey& key) const {
        auto hash = combined(key.type.hash_code(), std::hash<std::string_view>{}(key.lift));
        for (const auto& binding : key.bindings) {
            hash = combined(hash, binding.value.type().hash_code());
            hash = combined(hash, binding.hash);
        }
        return hash;
    }
};
} // namespace detail

class Calls {
    detail::Connections own_;
    detail::Connections* connections_;
    std::unordered_map<detail::CallKey, detail::PortRef, detail::CallHash> calls_;
    static thread_local Calls* current_;
    Calls* outer_ = std::exchange(current_, this);

  public:
    using Inputs = std::vector<detail::Endpoint>;

    explicit Calls(Inputs inputs = {}) : own_{std::move(inputs), {}}, connections_(&own_) {}
    Calls(const Calls&) = delete;
    Calls& operator=(const Calls&) = delete;
    ~Calls() { current_ = outer_; }

    // Fixed MAP-7 positions and RED-2 reductions use their parent's wiring.
    struct Position {};
    explicit Calls(Position) : connections_(current_ ? current_->connections_ : &own_) {}

    static Inputs inputs(std::span<const detail::PortRef> ports, bool key = false,
                         std::span<const std::size_t> split = {}) {
        Inputs saved;
        if (key) saved.emplace_back().producer = detail::producer_id();
        detail::Connections local;
        auto& connections = current_ ? *current_->connections_ : local;
        // MAP-2, MAP-7: repeated splits in this map select the same member.
        // A nested map can select a different key of the same collection.
        auto hash = [](const detail::Endpoint& source) { return detail::identity_hash(source); };
        std::unordered_map<detail::Endpoint, std::size_t, decltype(hash)> members(0, hash);
        for (std::size_t i = 0; i < ports.size(); ++i) {
            auto source = connections.resolve(ports[i]);
            if (std::find(split.begin(), split.end(), i) != split.end()) {
                auto& member = members[std::move(source)];
                if (!member) member = detail::producer_id();
                saved.emplace_back().producer = member;
            } else {
                saved.push_back(std::move(source));
            }
        }
        return saved;
    }

    // FN-14, RED-5: the SDK registers additional boundary sources as
    // the callback enters each child. Follow the returned slot, including
    // when it reuses a capture, instead of assuming registration order.
    static void inherit(const detail::PortRef& outer, const detail::PortRef& inner) {
        if (!current_ || !current_->outer_) return;
        auto& parent = *current_->outer_->connections_;
        auto& child = *current_->connections_;
        if (inner.source_kind() == detail::PortRef::SourceKind::Boundary) {
            const auto slot = child.boundary_slot(inner);
            if (child.inputs.size() <= slot) child.inputs.resize(slot + 1);
            child.inputs[slot] = parent.resolve(outer);
        } else if (inner.is_structural_source() && outer.is_structural_source()) {
            const auto& parts = outer.structural_children();
            std::size_t index = 0;
            for (const auto& part : inner.structural_children()) inherit(parts.at(index++), part);
        }
    }

    // MAP-7. Resolve after forwarding by the actual endpoint.
    static void map_entry(const detail::PortRef& split, const detail::PortRef& book,
                          const detail::PortRef& key, bool reference) {
        auto& connections = *current_->connections_;
        connections.entries.emplace(connections.resolve(split).producer,
                                    detail::MapEntry{book, key, reference ? split : key});
    }

    template <class Node, class... Readers, class... Args>
    static detail::PortRef map_reader(hgraph::Wiring& wiring, std::tuple<Readers...>, const Args&... args) {
        auto& connections = *current_->connections_;
        const detail::PortRef* key = nullptr;
        const auto find = [&](const auto& arg) -> const detail::MapEntry* {
            const auto source = connections.resolve(arg.erased());
            auto it = connections.entries.find(source.producer);
            if (it == connections.entries.end() || !source.path.empty()) return nullptr;
            key = &it->second.key;
            return &it->second;
        };
        const auto arguments = std::tie(args...);
        std::array<const detail::MapEntry*, sizeof...(Args)> entries{};
        ((entries[Readers::index] = find(std::get<Readers::index>(arguments))), ...);
        if (!key) return detail::add<Node>(wiring, args...);
        // The scalar key stands in for an unused book or designation.
        const auto port = [&](const detail::MapEntry* entry, detail::PortRef detail::MapEntry::*field) {
            return hgraph::Port<void>{wiring, entry ? entry->*field : *key};
        };
        using Mapped = detail::MapReader<Node, decltype(&Node::eval), decltype(&Node::stop), std::tuple<Readers...>>;
        return wire_reader<Mapped>(wiring, args..., hgraph::Port<void>{wiring, *key},
                                   port(entries[Readers::index], &detail::MapEntry::book)...,
                                   port(entries[Readers::index], &detail::MapEntry::previous)...);
    }

    // MAP-7: use argument-dependent lookup at instantiation. Only the
    // reader's unit includes graph_wiring.h, whose wire overload resolves
    // the generic private inputs. The public header has only generated.h.
    template <class Mapped, class... Args>
    static detail::PortRef wire_reader(hgraph::Wiring& wiring, const Args&... args) {
        // FN-3. Two fixed positions can wire identical ports in separate
        // Calls tables on one Wiring. A fresh scalar per miss keeps SDK
        // interning from sharing their state after schema resolution.
        const auto instance = static_cast<hgraph::Int>(detail::producer_id());
        if constexpr (requires { wire<Mapped>(wiring, args..., instance).erased(); }) {
            return wire<Mapped>(wiring, args..., instance).erased();
        } else {
            wire<Mapped>(wiring, args..., instance);
            return {};
        }
    }

    // MAP-7. Choose the stop hook only on a cache miss. Private inputs
    // do not participate in the call identity (FN-3, FN-9).
    template <class Node, class... Args>
    static detail::PortRef add_node(hgraph::Wiring& wiring, const Args&... args) {
        if constexpr (requires { typename Node::stop_readers; }) {
            if (current_ && !current_->connections_->entries.empty()) {
                return map_reader<Node>(wiring, typename Node::stop_readers{}, args...);
            }
        }
        return detail::add<Node>(wiring, args...);
    }

    // The connection that `make` wires for `Node` and `args`, once in this
    // graph. `args` are all that tells two of them apart. `Result` is the port
    // type of a node that is known by its specialization.
    template <class Node, class Result = void, class Make, class... Args>
    static detail::PortRef lookup(const Make& make, const Args&... args) {
        if (!current_) return make();
        detail::CallKey key{typeid(Node), {}, {}};
        if constexpr (requires { Node::specialization; }) {
            key.type = typeid(Result);
            key.lift = Node::specialization;
        } else if constexpr (requires { Node::predicate::comparison_id; }) {
            key.type = typeid(typename Node::comparison);
            key.lift = Node::predicate::comparison_id;
        }
        current_->bind(key, args...);
        if constexpr (requires { Node::slots; }) {
            std::vector<detail::Binding> written;
            written.swap(key.bindings);
            key.bindings.reserve(written.size());
            for (auto i : Node::slots) key.bindings.push_back(std::move(written[i]));
        }
        auto& table = current_->calls_;
        if (auto found = table.find(key); found != table.end()) return found->second;
        detail::PortRef port = make();
        // MAP-7, EXPR-7. A reference adapter can expose a structural input
        // or one of its parts. A dynamic designation keeps its own producer.
        if constexpr (requires(const detail::Endpoint& input) { Node::structural_origin(input); }) {
            const auto& input = std::any_cast<const detail::Endpoint&>(key.bindings.front().value);
            // A split names a member, not the collection's structural parts.
            if (input.path.empty() && !input.parts.empty()) {
                current_->connections_->origins.emplace(port.peered_node(), Node::structural_origin(input));
            }
        }
        table.emplace(std::move(key), port);
        return port;
    }

  private:
    // A connection is identified by its producer, any other argument by value.
    template <class... Args>
    void bind(detail::CallKey& key, const Args&... args) {
        key.bindings.reserve(sizeof...(Args));
        [[maybe_unused]] const auto add = [&]<class Arg>(const Arg& arg) {
            if constexpr (std::is_same_v<Arg, detail::PortRef>) {
                key.bindings.emplace_back(connections_->resolve(arg));
            } else if constexpr (requires { arg.erased(); }) {
                key.bindings.emplace_back(connections_->resolve(arg.erased()));
            } else {
                key.bindings.emplace_back(arg);
            }
        };
        (add(args), ...);
    }
};

// Return the same port type as SDK wiring. A sink still occupies a table entry.
template <class Node, class... Args>
auto shared_node(hgraph::Wiring& wiring, const Args&... args) {
    using Result = decltype(hgraph::wire<Node>(wiring, args...));
    [[maybe_unused]] auto port = Calls::lookup<Node, Result>(
        [&] { return Calls::add_node<Node>(wiring, args...); }, args...);
    if constexpr (requires { typename Result::schema; }) return Result{wiring, std::move(port)};
}

template <class Graph, class... Args>
auto compile_child(hgraph::Wiring& wiring, Calls::Inputs inputs, const Args&... args) {
    Calls scope(std::move(inputs));
    return hgraph::compile_subgraph<Graph>(wiring, args...);
}

} // namespace hglrt
