// The struct a connection was given as, where a graph declares a plain
// abstract one for it (TIME-9a): "A graph passes on the connection that it is
// given, whatever type it declares for it. A node has the type that it
// declares."
//
// The port of a type with a plain abstract struct in it, `Shape` or a
// `list<Shape, 2>`, is hgraph's `Port` of the declared fields: what a node is
// wired to, and what `erased()` gives. Beside it the specialization below
// holds the connection given, `own()`, whose schemas are those of the structs
// themselves. A `Round` given for a `Shape` is so still the `Round`: a graph
// asks its struct (`graph_is`), casts it back (`graph_cast`), and takes its
// whole value for a lifted call (`whole_port`).
//
// A struct, a tuple and a fixed list made of connections hold one for each
// part, as hgraph's structural source does. A growing list and a dictionary
// made in a graph are nodes, and hold what they were given for each key
// beside it (`parts`).
#pragma once

#include <hglrt/collections.h>
#include <hglrt/endpoints.h>
#include <hglrt/failure.h>
#include <hglrt/values.h>

#include <hgraph/types/generated.h>

#include <algorithm>
#include <concepts>
#include <cstddef>
#include <functional>
#include <memory>
#include <optional>
#include <source_location>
#include <type_traits>
#include <typeinfo>
#include <utility>
#include <vector>

namespace hglrt {

namespace detail {

using SchemaMeta = hgraph::TSValueTypeMetaData;

struct GivenFacts;
using GivenFactsRef = std::shared_ptr<const GivenFacts>;

/// What `source` says itself: that it, or a child of a structural one, stands
/// for none. Null where it says nothing.
GivenFactsRef facts_of(const hgraph::WiringPortRef& source);

} // namespace detail

/// A connection of a type with a plain abstract struct in it, and what the graph
/// knows of it that its schema does not say (TIME-9a.1). A connection made of
/// others keeps both of each.
struct GivenSource {
    GivenSource() = default;
    GivenSource(hgraph::WiringPortRef own) : source(std::move(own)), facts(detail::facts_of(source)) {}
    GivenSource(hgraph::WiringPortRef own, detail::GivenFactsRef known)
        : source(std::move(own)), facts(std::move(known)) {}

    hgraph::WiringPortRef source;
    detail::GivenFactsRef facts;
};

/// The value bundle of the temporal form of the struct `T` where a field, or a
/// part of one, is a `V?` with parts (`null_or`), whose value hgraph holds as a
/// mark and a V: `F`, the fields' own forms. The struct's ordinary bundle holds
/// such a field as an `Optional`, which no projection of it is (TYPE-9). It is
/// hgraph's named bundle, of `T`'s own name, so two structs with the same fields
/// stay apart (TYPE-3). `Parents` is hgraph's `BundleParents` of the forms that the
/// structs `T` inherits from have as connections, so that a connection of `T` is
/// one of each (TIME-9a).
template <class T, class Parents, class... F>
struct parted {};

namespace detail {

/// What the value bundle `T` of a struct's schema is a schema of: the struct,
/// and of hgraph's held form of a struct (`HeldNominalBundle`, RFC 0046), whose
/// fields' own forms are not the ones its ordinary bundle has, that struct.
template <class T>
struct bundle_origin {
    using type = T;
};
template <class T, class Parents, class... F>
struct bundle_origin<hgraph::HeldNominalBundle<T, Parents, F...>> {
    using type = T;
};
template <class T, class Parents, class... F>
struct bundle_origin<parted<T, Parents, F...>> {
    using type = T;
};
template <class T>
using bundle_origin_t = typename bundle_origin<T>::type;

/// Whether the schema `S` is that of a plain abstract struct.
template <class S>
struct plain_abstract_schema : std::false_type {};
template <class T, class... F>
struct plain_abstract_schema<hgraph::NominalTSB<T, F...>>
    : std::bool_constant<abstract_value<bundle_origin_t<T>>> {};

/// Whether the schema `S` is one, or has one in a child at any depth (TIME-9a.3).
template <class S>
struct abstract_within : std::false_type {};
template <class T, class... F>
struct abstract_within<hgraph::NominalTSB<T, F...>>
    : std::bool_constant<plain_abstract_schema<hgraph::NominalTSB<T, F...>>::value ||
                         (abstract_within<typename F::schema>::value || ...)> {};
template <class... F>
struct abstract_within<hgraph::UnNamedTSB<F...>> : std::bool_constant<(abstract_within<typename F::schema>::value || ...)> {};
template <class C, auto N>
struct abstract_within<hgraph::TSL<C, N>> : abstract_within<C> {};
template <class K, class V>
struct abstract_within<hgraph::TSD<K, V>> : abstract_within<V> {};

/// The schema of an entry of the dictionary, or of an element of the list, `S`.
template <class S>
struct part_schema {
    using type = hgraph::SIGNAL;
};
template <class C, auto N>
struct part_schema<hgraph::TSL<C, N>> {
    using type = C;
};
template <class K, class V>
struct part_schema<hgraph::TSD<K, V>> {
    using type = V;
};
template <class S>
using part_schema_t = typename part_schema<S>::type;

template <class S>
concept plain_abstract = plain_abstract_schema<S>::value;
template <class S>
concept holds_abstract = abstract_within<S>::value;

template <class S>
struct struct_of_schema {
    using type = void;
};
template <class T, class... F>
struct struct_of_schema<hgraph::NominalTSB<T, F...>> : bundle_origin<T> {};
template <class S>
using struct_of_schema_t = typename struct_of_schema<S>::type;

/// Whether a connection of `T` is one where a plain `S` is declared (TYPE-3).
template <class T, class S>
concept given_as = plain_abstract<S> && !std::same_as<T, S> && !std::is_void_v<struct_of_schema_t<T>> &&
                   widens_to<struct_of_schema_t<T>, struct_of_schema_t<S>>;

/// Whether `source` is of another struct than `declared` says, itself or in a
/// part.
bool is_given(const hgraph::WiringPortRef& source, const SchemaMeta* declared);

/// `source` as a node that declares `declared` has it: its own source for each
/// child, and the declared fields alone of a struct given for its parent.
hgraph::WiringPortRef declared_view(const hgraph::WiringPortRef& source, const SchemaMeta* declared);

/// The child of `own`, given for `declared`, that is the child of `declared` at
/// `at`: a struct has each field of its parent, by its name.
GivenSource given_child(const GivenSource& own, std::size_t at, const SchemaMeta* declared);

/// The structural source of `schema` with `children`, and what is known of each.
GivenSource structural_given(const SchemaMeta* schema, std::vector<GivenSource> children);

/// `own`, given for `declared`, with `part` for the child of `declared` at `at`
/// (EXPR-15). It keeps its struct, and each other child of it. None where `own`
/// is of no other struct than the declared one.
std::optional<GivenSource> replaced_given_child(const GivenSource& own, std::size_t at, GivenSource part,
                                                const SchemaMeta* declared);

/// `made`, which is `whole`, declared as `declared`, with one child replaced
/// (EXPR-15). TIME-9a.1: the write leaves the struct of `whole` as it was, one
/// that stands for none too.
GivenSource with_struct_of(const GivenSource& whole, GivenSource made, const SchemaMeta* declared);

/// `own`, which stands for none, as a connection of the struct of `silent`, one
/// of it that never ticks. What was written to a field of `own` is that field of
/// it, where the two have the field from one struct, whichever type `own` was
/// declared as when it was written.
hgraph::WiringPortRef none_as(const hgraph::WiringPortRef& own, const hgraph::WiringPortRef& silent);

/// `own`, a connection of the wiring around, as the child graph `child` captures
/// it. An input has one schema, so each child of a source that has another struct
/// than that schema says is captured apart.
hgraph::WiringPortRef captured_inside(hgraph::Wiring& child, const hgraph::WiringPortRef& own);

/// `own`, a connection of the wiring around, in the child graph `child`, whose
/// input `boundary` is that connection as `declared`.
hgraph::WiringPortRef within_child(hgraph::Wiring& child, const hgraph::WiringPortRef& own,
                                   const hgraph::WiringPortRef& boundary, const SchemaMeta* declared);

/// `x is S` (EXPR-34, condition 8) of a connection of the struct `own`, `asked` the schema
/// of S. Fails with `struct.unknown` where an abstract struct leaves it open.
bool struct_is(const SchemaMeta* own, const SchemaMeta* asked, std::source_location where);

/// The names of the nodes whose connection stands for none: an `else` left out
/// (`Never`), and a case that fails (`Unmatched`).
inline constexpr auto never_name = "hgl.never";
inline constexpr auto unmatched_name = "hgl.unmatched";

/// Whether `source` is of a node that stands for none.
bool stands_for_none(const hgraph::WiringPortRef& source);

/// The struct of a connection selected from several, as `Shape::selected` of
/// `hgl_lower` has it (TIME-9a.1): the one that all have, and else the declared
/// type. One that stands for none does not count.
class SelectedStruct {
  public:
    explicit SelectedStruct(const SchemaMeta* declared) : declared_(declared) {}

    /// Takes the struct of one more connection, null of one that stands for none.
    void take(const SchemaMeta* given);
    void take(const GivenSource& given);

    /// Whether every connection taken stands for none.
    [[nodiscard]] bool none() const { return selected_ == nullptr; }
    /// The struct that all have, null where the declared type is what is known.
    [[nodiscard]] const SchemaMeta* common() const;

  private:
    const SchemaMeta* declared_;
    const SchemaMeta* selected_ = nullptr;
};

/// Fails where `known`, the struct of a connection that a moving key or index
/// selects, is asked for more than its name.
[[noreturn]] void not_carried(const SchemaMeta* known, std::source_location where);

/// Fails with `struct.unknown` where a struct in `own` has no ordinary value to
/// give (TIME-9a, condition 2).
void check_whole(const hgraph::WiringPortRef& own, std::source_location where);

/// TIME-9a.3: a partial table of known parts cannot establish that every
/// element has a whole value.
bool is_whole(const GivenSource& given);

/// Fails where `given` has a part whose own struct a capture or a fold does not
/// carry yet.
void check_crossing(const GivenSource& given);

/// SET-1: a field copied from either source must also see silent key changes.
struct GivenChoice {
    hgraph::WiringPortRef selector;
    std::optional<hgraph::WiringPortRef> keys;
};

/// What is wired for a struct known only as its graph is built.
struct StructWiring {
    /// ERR-7, RED-2: cross a boundary whose parameter types are fixed
    /// before the concrete schema is known.
    hgraph::WiringPortRef (*send)(hgraph::Wiring&, const hgraph::WiringPortRef&);
    hgraph::WiringPortRef (*receive)(hgraph::Wiring&, const hgraph::WiringPortRef&);
    /// A connection of it that never ticks.
    hgraph::WiringPortRef (*never)(hgraph::Wiring&);
    /// A connection of `atomic<A>`, `A` an abstract struct it inherits from, of
    /// each whole value of it.
    hgraph::WiringPortRef (*whole)(hgraph::Wiring&, const hgraph::WiringPortRef&, const std::type_info& as);
    /// FN-11 for the concrete fields hidden by a collection's declared schema.
    hgraph::WiringPortRef (*incomplete)(hgraph::Wiring&, const hgraph::WiringPortRef&);
    /// Include key changes of fields introduced by this concrete struct.
    GivenChoice (*watch_keys)(hgraph::Wiring&, const GivenChoice&, const hgraph::WiringPortRef*,
                              const hgraph::WiringPortRef*);
    /// A connection of `bool`: whether it is valid and has no whole value.
    hgraph::WiringPortRef (*held_back)(hgraph::Wiring&, const hgraph::WiringPortRef&);
};
void register_struct_wiring(const SchemaMeta* schema, StructWiring wiring);
const StructWiring& struct_wiring(const SchemaMeta* schema);

/// The struct wiring of the schema `S`, registered once (structs.h).
template <class S>
void register_given();

/// The connection given for a key of a dictionary, or a position of a growing
/// list, that a graph makes.
using GivenParts = std::vector<std::pair<hgraph::Value, GivenSource>>;

/// A source of the wiring around, in a child graph that reads it.
using Reach = std::function<hgraph::WiringPortRef(const hgraph::WiringPortRef&)>;

/// A moving write can supply a part with no fixed name. Keep its original
/// parent so that a later write compares absolute list positions (IDX-7).
struct MovingPart {
    hgraph::WiringPortRef parent;
    hgraph::WiringPortRef key;
    hgraph::WiringPortRef active;
    GivenSource value;
    Caller site;
};

/// FN-11 precedes FN-12. Combine by maximum so any incomplete child
/// defers a read error until all arguments have passed admission.
using StructureState = hgraph::TS<hgraph::Int>;
inline constexpr hgraph::Int supplied = 0;
inline constexpr hgraph::Int unreadable = 1;
inline constexpr hgraph::Int incomplete = 2;

template <class E>
hgraph::Int guard_state(const E& input) {
    return input.valid() ? input.value() : supplied;
}

/// FN-6: a tick of an active concrete field also wakes the call when
/// the declared view and admission state both stay unchanged.
inline void publish_guard(hgraph::Out<StructureState>& out, hgraph::Int state, bool tick) {
    const auto previous = out.valid() ? out.value().template checked_as<hgraph::Int>() : supplied;
    if (tick || state != previous) {
        out.set(state);
    }
}

using Guard = std::optional<hgraph::WiringPortRef>;
Guard concrete_guard(hgraph::Wiring& wiring, const SchemaMeta* declared, const GivenSource& source);
Guard combine_guards(hgraph::Wiring& wiring, Guard left, Guard right);

/// What a graph knows of a connection beside its schema.
struct GivenFacts {
    /// The struct of a connection that a moving key or index selects from
    /// connections that all have it. The connection has the declared fields alone.
    const SchemaMeta* known = nullptr;
    /// Whether it stands for none: an `else` left out, or a case that fails. A
    /// field may be written to one, which so ticks and still has no struct.
    bool none = false;
    /// What is known of each child of its own schema. Empty where nothing is.
    std::vector<GivenFactsRef> children{};
    /// What each key was given, where a graph made it of its parts.
    std::shared_ptr<const GivenParts> parts{};
    /// A source of `parts`, in the wiring of the connection. Empty where each is
    /// of that wiring already.
    Reach reach{};
    /// Other parts may come from a collection of unknown contents.
    bool open_parts = false;
    /// TIME-9a.3: enumerate the possible producers at one key without
    /// wiring a read. An empty key asks about positions not named explicitly.
    /// Return false if an unknown producer could supply this key.
    std::function<bool(const hgraph::ValueView&, std::vector<GivenSource>&)> candidates{};
    /// The moving producers, including their fields and which writes
    /// still supply a part after later writes (IDX-7, TIME-9a.1).
    std::function<std::vector<MovingPart>(hgraph::Wiring&, const Reach&)> moving_parts{};
    /// IDX-7: fixed writes also install the callback to mask prior writes.
    /// Only an unnamed producer needs a run-time key.
    bool has_moving_parts() const {
        return parts && std::ranges::any_of(*parts, [](const auto& entry) { return !entry.first.has_value(); });
    }

    /// IDX-7: test a fixed name or a moving write against the resulting
    /// collection before counting its concrete fields for admission.
    hgraph::WiringPortRef (*present)(hgraph::Wiring&, const hgraph::WiringPortRef&, const hgraph::ValueView&,
                                     const MovingPart*) = nullptr;
    /// A fixed read after a moving write needs the concrete fields of the
    /// current source. Wire them only for the keys the graph actually reads.
    std::function<std::optional<GivenSource>(hgraph::Wiring&, const hgraph::ValueView&, const Reach&)> lookup{};
};

/// What connections taken one at a time have in common where one connection is to
/// stand for them (TIME-9a.1): the struct whose fields it carries, and what is known
/// beside them. A selection and a crossing into another host both ask it.
class CarriedStruct {
  public:
    explicit CarriedStruct(const SchemaMeta* declared) : declared_(declared), selected_(declared) {}

    void take(const GivenSource& given);

    /// Whether every connection taken stands for none.
    [[nodiscard]] bool none() const { return selected_.none(); }
    /// The struct that all have, null where the declared type is what is known.
    [[nodiscard]] const SchemaMeta* common() const { return selected_.common(); }
    /// The struct whose fields each of them has: the common one, and the declared
    /// one where there is none or where one is known by its name alone.
    [[nodiscard]] const SchemaMeta* own() const;
    /// What `own` does not say. Null where it says all.
    [[nodiscard]] GivenFactsRef facts() const;

  private:
    const SchemaMeta* declared_;
    SelectedStruct selected_;
    bool carried_ = true;
};

/// TIME-9a.1: the common struct of each position. Different positions
/// of a fixed list can require different schemas across the same switch.
struct SelectionShape {
    const SchemaMeta* declared;
    const SchemaMeta* own;
    const SchemaMeta* transport;
    GivenFactsRef facts;
    std::vector<SelectionShape> children;
    // An open collection travels in slot zero. The following slots carry
    // the separate producers of its keys where the graph knows them.
    std::vector<hgraph::Value> keys{};
    decltype(GivenFacts::present) present = nullptr;
    /// IDX-7: moving writes can supply keys outside the named slots.
    bool open_parts = false;

    static SelectionShape join(const SchemaMeta* declared, const std::vector<GivenSource>& sources);
    hgraph::WiringPortRef pack(hgraph::Wiring& wiring, GivenSource source) const;
    using Sample = std::function<hgraph::WiringPortRef(hgraph::WiringPortRef, i64)>;
    GivenSource unpack(const hgraph::WiringPortRef& source, const Sample& sample, bool several, i64 index = 0) const;
};

/// `facts` of a connection in a child graph, which reaches a part by `reach` as
/// it is read.
GivenFactsRef reached(const GivenFactsRef& facts, const Reach& reach);

/// The connection given for one of the parts of `facts`.
GivenSource given_part(const GivenFacts& facts, const GivenSource& part);

/// Append the sources of one part. A known absence succeeds with no
/// sources. An unknown source prevents a join at this key (TIME-9a.1).
bool part_candidates(const GivenFactsRef& facts, const hgraph::ValueView& key, std::vector<GivenSource>& into);

/// TIME-9a.1: resolve a named part, including the result of earlier writes.
std::optional<GivenSource> given_at_key(hgraph::Wiring& wiring, const GivenFactsRef& facts,
                                        const hgraph::ValueView& key);

/// A missing alternative contributes no struct and supplies no value.
/// Join the concrete sources of each field and nested collection separately.
GivenSource choose_given(hgraph::Wiring& wiring, const SchemaMeta* declared, const GivenChoice& condition,
                         const std::optional<GivenSource>& before, const std::optional<GivenSource>& after);

/// Follow the selected producer of one leaf of a structural connection.
hgraph::WiringPortRef chosen_leaf(hgraph::Wiring& wiring, const GivenChoice& condition,
                                 const hgraph::WiringPortRef* before, const hgraph::WiringPortRef* after);

/// `source` as a port of `S` keeps it.
template <class S>
hgraph::Port<S> given_port(hgraph::Wiring* wiring, GivenSource given) {
    if constexpr (holds_abstract<S>) {
        return hgraph::Port<S>{wiring, std::move(given)};
    } else {
        return hgraph::Port<S>{wiring, std::move(given.source)};
    }
}

/// A connection of `S` as the child graph `child` has it: its input `boundary`,
/// which has the declared fields, and what the graph around knows of it. The
/// source that `own` gives there, and each part, is captured as it is read.
template <class S>
hgraph::Port<S> given_inside(hgraph::Wiring& child, const hgraph::WiringPortRef& boundary,
                             std::function<hgraph::WiringPortRef()> own, const GivenFactsRef& facts) {
    const Reach reach = [&child](const hgraph::WiringPortRef& part) { return captured_inside(child, part); };
    hgraph::Port<S> port{child, GivenSource{boundary, reached(facts, reach)}};
    port.defer_own([&child, own = std::move(own), boundary] {
        return within_child(child, own(), boundary, hgraph::schema_descriptor<S>::ts_meta());
    });
    return port;
}

/// A child of the schema `S`, in a connection that a graph makes of others.
template <class S>
using child_source_t = std::conditional_t<holds_abstract<S>, GivenSource, hgraph::WiringPortRef>;

} // namespace detail

/// What a key or an index selects from (TIME-9a.1), as `IndexSource` of
/// `hgl_lower` has decided it.
enum class IndexSource {
    /// The one part that the key or the position names.
    fixed,
    /// Every part: a key or an index that moves, or a count from an end that does.
    moving,
    /// Every part where the ordinary index is below zero, which counts from it.
    at_build,
};

/// Whether a selection at `offset` is from every part.
constexpr bool moves(IndexSource source, i64 offset) {
    return source == IndexSource::moving || (source == IndexSource::at_build && offset < 0);
}

/// The connection that `port` was given.
template <class S>
detail::child_source_t<S> own_source(const hgraph::Port<S>& port) {
    if constexpr (detail::holds_abstract<S>) {
        return port.given();
    } else {
        return port.erased();
    }
}

} // namespace hglrt

/// hgraph's port, of a type with a plain abstract struct in it. It has every
/// member hgraph's own has.
template <class S>
    requires hglrt::detail::holds_abstract<S>
class hgraph::Port<S> {
  public:
    using schema = S;

    Port() noexcept = default;
    Port(const WiringInstance* node, std::vector<std::size_t> path)
        : Port(nullptr, WiringPortRef::peered_source(node, std::move(path), meta())) {}
    Port(Wiring& wiring, const WiringInstance* node, std::vector<std::size_t> path)
        : Port(&wiring, WiringPortRef::peered_source(node, std::move(path), meta())) {}
    Port(Wiring* wiring, const WiringInstance* node, std::vector<std::size_t> path)
        : Port(wiring, WiringPortRef::peered_source(node, std::move(path), meta())) {}
    explicit Port(WiringPortRef source) : Port(nullptr, std::move(source)) {}
    Port(Wiring& wiring, WiringPortRef source) : Port(&wiring, std::move(source)) {}
    /// `source` may be of a struct that inherits from the one declared.
    Port(Wiring* wiring, WiringPortRef source) : Port(wiring, hglrt::GivenSource{std::move(source)}) {}
    Port(Wiring& wiring, hglrt::GivenSource given) : Port(&wiring, std::move(given)) {}
    Port(Wiring* wiring, hglrt::GivenSource given)
        : wiring_(wiring), declared_(hglrt::detail::declared_view(given.source, meta())),
          facts_(std::move(given.facts)) {
        if (hglrt::detail::is_given(given.source, meta())) {
            own_ = std::move(given.source);
        }
    }
    /// TIME-9a.1: a `Round` given for a `Shape` stays a `Round`.
    template <class T>
        requires hglrt::detail::given_as<T, S>
    Port(const Port<T>& given) : Port(given.wiring(), hglrt::own_source(given)) {
        hglrt::detail::register_given<T>();
    }

    [[nodiscard]] const WiringInstance* node() const noexcept { return declared_.peered_node_or_null(); }
    [[nodiscard]] const std::vector<std::size_t>& path() const noexcept { return declared_.peered_path_or_empty(); }
    [[nodiscard]] GraphEdgeSourceKind output_kind() const noexcept { return declared_.peered_output_kind_or_default(); }
    [[nodiscard]] Wiring* wiring() const noexcept { return wiring_; }
    [[nodiscard]] Wiring& checked_wiring() const {
        if (wiring_ == nullptr) {
            throw std::logic_error("Port does not carry a wiring context");
        }
        return *wiring_;
    }
    template <class Out>
    [[nodiscard]] Port<Out> as() const {
        if constexpr (std::same_as<Out, S>) {
            return *this;
        } else {
            graph_wiring_detail::validate_port_cast_schema<Out>(declared_.schema);
            return Port<Out>{wiring_, declared_};
        }
    }

    /// The connection as a node takes it: the declared fields.
    [[nodiscard]] WiringPortRef erased() const { return declared_; }
    [[nodiscard]] operator WiringPortRef() const { return declared_; }

    /// CTRL-1, TIME-9a.1: the declared fields have boundary slots already.
    /// Capture the concrete source only if a composed branch needs it.
    /// Copies of a binding share that capture.
    void defer_own(std::function<WiringPortRef()> capture) {
        deferred_ = std::make_shared<Deferred>(Deferred{std::move(capture), {}});
    }

    /// The connection given.
    [[nodiscard]] const WiringPortRef& own() const {
        if (deferred_) {
            if (!deferred_->source) {
                deferred_->source = deferred_->capture();
                deferred_->capture = {};
            }
            return *deferred_->source;
        }
        return own_ ? *own_ : declared_;
    }
    /// The connection given, and what is known of it.
    [[nodiscard]] hglrt::GivenSource given() const { return {own(), facts_}; }
    [[nodiscard]] const hglrt::detail::GivenFactsRef& facts() const { return facts_; }
    void set_facts(hglrt::detail::GivenFacts facts) {
        facts_ = std::make_shared<const hglrt::detail::GivenFacts>(std::move(facts));
    }
    void set_facts(hglrt::detail::GivenFactsRef facts) { facts_ = std::move(facts); }

    /// TIME-9a.1: keep the ordinary reader for the declared view. A
    /// member write, cast or whole read also needs the concrete fields.
    void set_selected(hglrt::GivenSource selected) {
        deferred_.reset();
        own_ = std::move(selected.source);
        facts_ = std::move(selected.facts);
    }

    /// What each key was given, where a graph made this of its parts.
    [[nodiscard]] const hglrt::detail::GivenParts* parts() const {
        return facts_ != nullptr ? facts_->parts.get() : nullptr;
    }
    void set_parts(hglrt::detail::GivenParts parts, decltype(hglrt::detail::GivenFacts::present) present) {
        set_facts({.parts = std::make_shared<const hglrt::detail::GivenParts>(std::move(parts)), .present = present});
    }
    /// One of `parts()` as this port's wiring takes it.
    [[nodiscard]] Port<hglrt::detail::part_schema_t<S>> part(const hglrt::GivenSource& given) const {
        return {wiring_, hglrt::detail::given_part(*facts_, given)};
    }
    /// True of a connection that stands for none. It has no struct to compare
    /// with another's (TIME-9a.1).
    [[nodiscard]] bool stands_for_none() const { return facts_ != nullptr && facts_->none; }

    /// The struct of a connection that has the declared fields alone
    /// (`GivenFacts::known`). Null otherwise.
    [[nodiscard]] const TSValueTypeMetaData* known() const { return facts_ != nullptr ? facts_->known : nullptr; }
    /// The struct of the connection given, null of one that stands for none.
    [[nodiscard]] const TSValueTypeMetaData* given_struct() const {
        return stands_for_none() ? nullptr : known() != nullptr ? known() : own().schema;
    }

  private:
    template <class Other>
    friend class Port;

    static const TSValueTypeMetaData* meta() { return schema_descriptor<S>::ts_meta(); }

    struct Deferred {
        std::function<WiringPortRef()> capture;
        std::optional<WiringPortRef> source;
    };

    std::shared_ptr<Deferred> deferred_;
    Wiring* wiring_{nullptr};
    WiringPortRef declared_{};
    std::optional<WiringPortRef> own_{};
    hglrt::detail::GivenFactsRef facts_{};
};

namespace hglrt {

/// `shape is Round` of a plain connection in a graph (EXPR-34, condition 8), an
/// ordinary `bool` known as the graph is built. `R` is the schema of the type
/// asked for. A generic graph can ask for one that is no struct, which no
/// connection of a struct is (condition 3).
template <class R, class S>
bool graph_is(const hgraph::Port<S>& port, std::source_location where = std::source_location::current()) {
    if constexpr (std::is_void_v<detail::struct_of_schema_t<R>>) {
        return false;
    } else if constexpr (detail::holds_abstract<S>) {
        if (port.stands_for_none()) {
            return false;
        }
        if (port.known() != nullptr) {
            return detail::struct_is(port.known(), hgraph::schema_descriptor<R>::ts_meta(), where);
        }
        return detail::struct_is(port.own().schema, hgraph::schema_descriptor<R>::ts_meta(), where);
    }
    return detail::struct_is(port.erased().schema, hgraph::schema_descriptor<R>::ts_meta(), where);
}

/// What `shape as Round` of a plain connection gives in a graph (EXPR-34,
/// condition 9): "`x` itself where its struct is an S, and else one that holds a
/// null".
template <class R>
struct GraphCast {
    std::optional<hgraph::Port<R>> given;

    [[nodiscard]] bool present() const { return given.has_value(); }
    /// The connection, on a path where a null test proves one.
    [[nodiscard]] const hgraph::Port<R>& value() const { return *given; }
};

/// EXPR-34.9: reassemble a cast inside a branch without reading its fields.
template <class R>
GraphCast<R> branch_cast(const hgraph::Port<R>& port, bool present) {
    return present ? GraphCast<R>{port} : GraphCast<R>{};
}

template <class R, class S>
GraphCast<R> graph_cast(const hgraph::Port<S>& port, std::source_location where = std::source_location::current()) {
    if (!graph_is<R>(port, where)) {
        return {};
    }
    if constexpr (std::is_void_v<detail::struct_of_schema_t<R>>) {
        return {};
    } else if constexpr (detail::given_as<S, R>) {
        // A `Round` as a `Shape` is given for one, as where a call widens it.
        return {hgraph::Port<R>{port}};
    } else {
        if constexpr (detail::holds_abstract<S>) {
            if (port.known() != nullptr) {
                detail::not_carried(port.known(), where);
            }
        }
        return {detail::given_port<R>(port.wiring(), own_source(port))};
    }
}

} // namespace hglrt
