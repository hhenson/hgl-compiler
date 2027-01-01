// What a graph knows of the struct of a connection it is given (given.h,
// TIME-9a).
#include <hglrt/given.h>

#include <hgraph/types/subgraph_wiring.h>

#include <algorithm>
#include <mutex>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <unordered_map>

namespace hglrt::detail {
namespace {

using hgraph::TSTypeKind;
using hgraph::WiringPortRef;

constexpr const char* unbound = "hglrt: a given connection is not bound";

bool is_struct(const SchemaMeta* schema) {
    return schema != nullptr && schema->kind == TSTypeKind::TSB && schema->value_schema != nullptr &&
           schema->value_schema->bundle_hierarchy != nullptr;
}

bool is_abstract(const SchemaMeta* schema) { return is_struct(schema) && schema->value_schema->is_abstract_bundle(); }

/// Whether the struct of `schema` inherits from that of `parent`, or is it.
bool inherits_from(const SchemaMeta* schema, const SchemaMeta* parent) {
    return hgraph::TypeRegistry::instance().value_is_a(schema->value_schema, parent->value_schema);
}

/// How many children the schema of a struct, a tuple or a fixed list has, and
/// none for any other.
std::size_t child_count(const SchemaMeta* schema) {
    if (schema->kind == TSTypeKind::TSB) {
        return schema->field_count();
    }
    return schema->kind == TSTypeKind::TSL && !schema->is_unbounded_tsl() ? schema->fixed_size() : 0;
}

const SchemaMeta* child_schema(const SchemaMeta* schema, std::size_t at) {
    return schema->kind == TSTypeKind::TSB ? schema->fields()[at].type : schema->element_ts();
}

/// The child of `source` at `at`. A structural source has one of its own.
WiringPortRef child_of(const WiringPortRef& source, std::size_t at) {
    return projected_child(source, at, child_schema(source.schema, at), unbound);
}

/// What `facts` says of the child at `at`. A part of none is none, but for one
/// that was written.
GivenFactsRef facts_of_child(const GivenFactsRef& facts, std::size_t at) {
    if (facts == nullptr || (facts->none && facts->children.empty())) {
        return facts;
    }
    return at < facts->children.size() ? facts->children[at] : nullptr;
}

/// The facts of a connection with `children`, null where none has any.
GivenFactsRef facts_with(std::vector<GivenFactsRef> children) {
    if (std::ranges::all_of(children, [](const auto& child) { return child == nullptr; })) {
        return nullptr;
    }
    return std::make_shared<const GivenFacts>(GivenFacts{.children = std::move(children)});
}

/// Whether `schema` is of another struct than `declared`, which it inherits from.
bool is_other_struct(const SchemaMeta* schema, const SchemaMeta* declared) {
    return schema != declared && is_struct(schema) && is_abstract(declared) &&
           schema->value_schema != declared->value_schema && inherits_from(schema, declared);
}

/// Where the struct of `schema` has the field `name`.
std::optional<std::size_t> field_place(const SchemaMeta* schema, std::string_view name) {
    for (std::size_t at = 0; at < schema->field_count(); ++at) {
        if (name == schema->fields()[at].name) {
            return at;
        }
    }
    return std::nullopt;
}

/// Where the struct of `schema` has the field at `at` of `declared`, its parent:
/// each field of a parent has a place of its own in it (TYPE-3).
std::size_t place_in(const SchemaMeta* schema, std::size_t at, const SchemaMeta* declared) {
    if (const auto place = field_place(schema, declared->fields()[at].name)) {
        return *place;
    }
    throw std::logic_error("hglrt: a struct has no field of its parent's");
}

/// Whether the struct of `schema` has its field `name` from a struct that the
/// one of `other` inherits from too, or is. Two that only have a field of one
/// name do not share it.
bool shares_field(const SchemaMeta* schema, const SchemaMeta* other, std::string_view name) {
    const auto& registry = hgraph::TypeRegistry::instance();
    const auto gives = [&](const hgraph::ValueTypeMetaData* from) {
        return registry.value_is_a(other->value_schema, from) &&
               std::ranges::any_of(std::span{from->fields, from->field_count},
                                   [&](const auto& field) { return name == field.name; });
    };
    return gives(schema->value_schema) ||
           std::ranges::any_of(schema->value_schema->bundle_hierarchy->ancestors,
                               [&](const auto& ancestor) { return gives(ancestor.first); });
}

bool same_shape(const SchemaMeta* schema, const SchemaMeta* declared) {
    return schema != nullptr && declared != nullptr && schema->kind == declared->kind &&
           child_count(schema) == child_count(declared);
}

WiringPortRef stamped(WiringPortRef source, const SchemaMeta* declared) {
    source.schema = declared;
    source.observation_schema = nullptr;
    return source;
}

/// Whether a struct in `schema`, that has no source of its own to say more, is
/// abstract or holds no ordinary value.
bool open_schema(const SchemaMeta* schema) {
    if (is_abstract(schema)) {
        return true;
    }
    switch (schema->kind) {
    case TSTypeKind::TSB:
        for (std::size_t at = 0; at < schema->field_count(); ++at) {
            const auto* child = child_schema(schema, at);
            // TYPE-12: a struct with a window in a field is no ordinary value.
            if ((is_struct(schema) && child->kind == TSTypeKind::TSW) || open_schema(child)) {
                return true;
            }
        }
        return false;
    case TSTypeKind::TSL:
    case TSTypeKind::TSD:
        return open_schema(schema->element_ts());
    default:
        return false;
    }
}

bool open_source(const WiringPortRef& source) {
    if (!source.is_structural_source() || child_count(source.schema) == 0) {
        return open_schema(source.schema);
    }
    if (is_abstract(source.schema)) {
        return true;
    }
    for (std::size_t at = 0; at < child_count(source.schema); ++at) {
        const auto child = child_of(source, at);
        if ((is_struct(source.schema) && child.schema->kind == TSTypeKind::TSW) || open_source(child)) {
            return true;
        }
    }
    return false;
}

std::string named(const SchemaMeta* schema) { return "`" + std::string{schema->value_schema->bundle_local_name()} + "`"; }

struct Registered {
    std::mutex mutex;
    std::unordered_map<const SchemaMeta*, StructWiring> of;
};
Registered& registered() {
    static Registered kept;
    return kept;
}

} // namespace

bool is_given(const WiringPortRef& source, const SchemaMeta* declared) {
    if (source.schema == nullptr || declared == nullptr) {
        return false;
    }
    if (is_other_struct(source.schema, declared)) {
        return true;
    }
    if (!same_shape(source.schema, declared)) {
        return false;
    }
    if (!source.is_structural_source() && source.schema == declared) {
        return false;
    }
    for (std::size_t at = 0; at < child_count(declared); ++at) {
        if (is_given(child_of(source, at), child_schema(declared, at))) {
            return true;
        }
    }
    return false;
}

WiringPortRef declared_view(const WiringPortRef& source, const SchemaMeta* declared) {
    if (!is_given(source, declared)) {
        return stamped(source, declared);
    }
    std::vector<WiringPortRef> children;
    children.reserve(child_count(declared));
    for (std::size_t at = 0; at < child_count(declared); ++at) {
        const std::size_t place = is_other_struct(source.schema, declared) ? place_in(source.schema, at, declared) : at;
        children.push_back(declared_view(child_of(source, place), child_schema(declared, at)));
    }
    return WiringPortRef::structural_source(declared, std::move(children));
}

GivenSource given_child(const GivenSource& own, std::size_t at, const SchemaMeta* declared) {
    const auto* schema = own.source.schema;
    const std::size_t place = is_other_struct(schema, declared) ? place_in(schema, at, declared) : at;
    return {child_of(own.source, place), facts_of_child(own.facts, place)};
}

GivenSource structural_given(const SchemaMeta* schema, std::vector<GivenSource> children) {
    std::vector<WiringPortRef> sources;
    std::vector<GivenFactsRef> facts;
    sources.reserve(children.size());
    facts.reserve(children.size());
    for (auto& child : children) {
        sources.push_back(std::move(child.source));
        facts.push_back(std::move(child.facts));
    }
    return {WiringPortRef::structural_source(schema, std::move(sources)), facts_with(std::move(facts))};
}

std::optional<GivenSource> replaced_given_child(const GivenSource& own, std::size_t at, GivenSource part,
                                                const SchemaMeta* declared) {
    const auto* schema = own.source.schema;
    if (!is_other_struct(schema, declared)) {
        return std::nullopt;
    }
    const std::size_t place = place_in(schema, at, declared);
    std::vector<GivenSource> children;
    children.reserve(schema->field_count());
    for (std::size_t from = 0; from < schema->field_count(); ++from) {
        children.push_back(from == place ? std::move(part) : given_child(own, from, schema));
    }
    return with_struct_of(own, structural_given(schema, std::move(children)), declared);
}

GivenSource with_struct_of(const GivenSource& whole, GivenSource made, const SchemaMeta* declared) {
    if (whole.facts == nullptr || !is_abstract(declared) || (whole.facts->known == nullptr && !whole.facts->none)) {
        return made;
    }
    GivenFacts facts;
    facts.known = whole.facts->known;
    facts.none = whole.facts->none;
    // One entry for each child, also where nothing is known of any: a written
    // one is not none.
    facts.children = made.facts != nullptr ? made.facts->children
                                           : std::vector<GivenFactsRef>(child_count(made.source.schema));
    made.facts = std::make_shared<const GivenFacts>(std::move(facts));
    return made;
}

WiringPortRef none_as(const WiringPortRef& own, const WiringPortRef& silent) {
    const auto* schema = silent.schema;
    std::vector<WiringPortRef> children;
    children.reserve(child_count(schema));
    for (std::size_t at = 0; at < child_count(schema); ++at) {
        const std::string_view name{schema->fields()[at].name};
        const auto place = field_place(own.schema, name);
        children.push_back(place && shares_field(own.schema, schema, name) ? child_of(own, *place)
                                                                           : child_of(silent, at));
    }
    return declared_view(WiringPortRef::structural_source(schema, std::move(children)), schema);
}

GivenFactsRef facts_of(const WiringPortRef& source) {
    if (stands_for_none(source)) {
        return std::make_shared<const GivenFacts>(GivenFacts{.none = true});
    }
    if (source.schema == nullptr || !source.is_structural_source()) {
        return nullptr;
    }
    std::vector<GivenFactsRef> children;
    children.reserve(child_count(source.schema));
    for (std::size_t at = 0; at < child_count(source.schema); ++at) {
        children.push_back(facts_of(child_of(source, at)));
    }
    return facts_with(std::move(children));
}

GivenFactsRef reached(const GivenFactsRef& facts, const Reach& reach) {
    if (!reach || facts == nullptr || (!facts->parts && facts->children.empty())) {
        return facts;
    }
    GivenFacts made = *facts;
    if (made.parts) {
        made.reach = facts->reach ? Reach{[around = facts->reach, reach](const WiringPortRef& part) {
            return reach(around(part));
        }}
                                  : reach;
    }
    for (auto& child : made.children) {
        child = reached(child, reach);
    }
    return std::make_shared<const GivenFacts>(std::move(made));
}

GivenSource given_part(const GivenFacts& facts, const GivenSource& part) {
    return facts.reach ? GivenSource{facts.reach(part.source), reached(part.facts, facts.reach)} : part;
}

std::optional<GivenSource> given_at_key(hgraph::Wiring& wiring, const GivenFactsRef& facts,
                                        const hgraph::ValueView& key) {
    if (!facts || !facts->parts) {
        return std::nullopt;
    }
    if (facts->lookup) {
        return facts->lookup(wiring, key, facts->reach);
    }
    for (const auto& [name, given] : *facts->parts) {
        if (name.has_value() && name.equals(key)) {
            return given_part(*facts, given);
        }
    }
    return std::nullopt;
}

namespace {
using Flag = StructureState;

/// FN-11: a change of admission wakes the lifted call, even if only a
/// field beyond the declared ones became complete.
struct EitherHeld {
    static constexpr auto name = "hgl.either_held";

    static void eval(hgraph::In<"left", Flag, hgraph::InputValidity::Unchecked> left,
                     hgraph::In<"right", Flag, hgraph::InputValidity::Unchecked> right, hgraph::Out<Flag> out) {
        out.set(std::max(guard_state(left), guard_state(right)));
    }
};

/// A nested collection's moving parts count only on the selected side.
struct SelectedGuard {
    static constexpr auto name = "hgl.selected_guard";

    static void eval(hgraph::In<"choose", hgraph::TS<hgraph::Bool>, hgraph::InputValidity::Unchecked> choose,
                     hgraph::In<"guard", Flag, hgraph::InputValidity::Unchecked> guard, hgraph::Out<Flag> out) {
        const bool active = choose.valid() && choose.value();
        publish_guard(out, active ? guard_state(guard) : supplied, active && guard.modified());
    }
};

Guard selected_guard(hgraph::Wiring& wiring, const WiringPortRef& selector, Guard guard) {
    if (!guard) {
        return std::nullopt;
    }
    return hgraph::wire<SelectedGuard>(wiring, hgraph::Port<hgraph::TS<hgraph::Bool>>{wiring, selector},
                                       hgraph::Port<Flag>{wiring, *guard}).erased();
}
} // namespace

Guard combine_guards(hgraph::Wiring& wiring, Guard left, Guard right) {
    if (!left || !right) {
        return left ? left : right;
    }
    return hgraph::wire<EitherHeld>(wiring, hgraph::Port<Flag>{wiring, *left},
                                    hgraph::Port<Flag>{wiring, *right}).erased();
}

GivenSource choose_given(hgraph::Wiring& wiring, const SchemaMeta* declared, const GivenChoice& condition,
                         const std::optional<GivenSource>& before, const std::optional<GivenSource>& after) {
    SelectedStruct selected{declared};
    if (before) {
        selected.take(*before);
    }
    if (after) {
        selected.take(*after);
    }
    const auto* common = selected.common();
    // TIME-9a.1: none contributes no struct. Supply the concrete shape's
    // silent fields while preserving any shared fields written to none.
    if (common) {
        const auto widen_none = [common, &wiring](const GivenSource& own) {
            return GivenSource{none_as(own.source, struct_wiring(common).never(wiring)), own.facts};
        };
        if (before && before->facts && before->facts->none && before->source.schema != common) {
            return choose_given(wiring, declared, condition, widen_none(*before), after);
        }
        if (after && after->facts && after->facts->none && after->source.schema != common) {
            return choose_given(wiring, declared, condition, before, widen_none(*after));
        }
    }
    // TIME-9a.1: only project the extra fields when both sources actually
    // carry them. A selection with only a known name has no such fields.
    const auto carries = [common](const std::optional<GivenSource>& source) {
        return !source || source->source.schema == common;
    };
    const auto* schema = common && carries(before) && carries(after) ? common : declared;
    GivenSource made;
    if (const auto count = child_count(schema)) {
        const auto choice = schema == common
                                ? struct_wiring(common).watch_keys(wiring, condition, before ? &before->source : nullptr,
                                                                  after ? &after->source : nullptr)
                                : condition;
        std::vector<GivenSource> children;
        children.reserve(count);
        for (std::size_t at = 0; at < count; ++at) {
            const auto child = [&](const std::optional<GivenSource>& source) -> std::optional<GivenSource> {
                if (!source) {
                    return std::nullopt;
                }
                return given_child(*source, at, schema);
            };
            children.push_back(choose_given(wiring, child_schema(schema, at), choice, child(before), child(after)));
        }
        made = structural_given(schema, std::move(children));
    } else {
        made.source = chosen_leaf(wiring, condition, before ? &before->source : nullptr,
                                  after ? &after->source : nullptr);
    }

    GivenFacts facts = made.facts ? *made.facts : GivenFacts{};
    facts.none = selected.none();
    facts.known = schema == declared ? common : nullptr;
    if (schema->kind == TSTypeKind::TSD || schema->is_unbounded_tsl()) {
        // A nested dictionary or list has its own key space. Defer the
        // join until a read names a key, including one absent on one side.
        GivenParts parts;
        const auto include = [&](const std::optional<GivenSource>& source) {
            if (!source || (source->facts && source->facts->none)) {
                return;
            }
            if (!source->facts || !source->facts->parts) {
                facts.open_parts = true;
                return;
            }
            facts.open_parts = facts.open_parts || source->facts->open_parts;
            // Both alternatives share the collection schema. An empty
            // constant has no presence check of its own (IDX-7, FN-11).
            if (source->facts->present) {
                facts.present = source->facts->present;
            }
            for (const auto& [name, part] : *source->facts->parts) {
                parts.emplace_back(name.has_value() ? hgraph::Value{name.view()} : hgraph::Value{},
                                   given_part(*source->facts, part));
            }
        };
        include(before);
        include(after);
        facts.parts = std::make_shared<const GivenParts>(std::move(parts));
        facts.candidates = [before, after](const hgraph::ValueView& key, std::vector<GivenSource>& into) {
            return (!before || part_candidates(before->facts, key, into)) &&
                   (!after || part_candidates(after->facts, key, into));
        };
        facts.moving_parts = [before, after, selector = condition.selector](hgraph::Wiring& here, const Reach& reach) {
            std::vector<MovingPart> parts;
            const auto append = [&](const std::optional<GivenSource>& source, bool side) {
                if (!source || !source->facts || !source->facts->moving_parts) {
                    return;
                }
                const auto held = reached(source->facts, reach);
                const GivenChoice choose{reach ? reach(selector) : selector, std::nullopt};
                for (auto& part : held->moving_parts(here, held->reach)) {
                    part.active = chosen_leaf(here, choose, side ? nullptr : &part.active, side ? &part.active : nullptr);
                    parts.push_back(std::move(part));
                }
            };
            append(before, false);
            append(after, true);
            return parts;
        };
        facts.lookup = [condition, before, after, element = schema->element_ts()](
                           hgraph::Wiring& here, const hgraph::ValueView& key,
                           const Reach& reach) -> std::optional<GivenSource> {
            bool unknown = false;
            const auto read = [&](const std::optional<GivenSource>& source) -> std::optional<GivenSource> {
                if (!source || (source->facts && source->facts->none)) {
                    return std::nullopt;
                }
                const auto& held = source->facts;
                auto part = given_at_key(here, reached(held, reach), key);
                if (!part && (!held || !held->parts || held->open_parts)) {
                    unknown = true;
                }
                return part;
            };
            auto left = read(before);
            auto right = read(after);
            if (unknown || (!left && !right)) {
                return std::nullopt;
            }
            auto choice = condition;
            if (reach) {
                choice.selector = reach(condition.selector);
                if (condition.keys) {
                    choice.keys = reach(*condition.keys);
                }
            }
            return choose_given(here, element, choice, left, right);
        };
    }
    if (facts.none || facts.known || facts.parts) {
        made.facts = std::make_shared<const GivenFacts>(std::move(facts));
    }
    return made;
}

WiringPortRef captured_inside(hgraph::Wiring& child, const WiringPortRef& own) {
    if (!is_given(own, own.schema)) {
        return child.capture_outer_source(own);
    }
    std::vector<WiringPortRef> children;
    children.reserve(child_count(own.schema));
    for (std::size_t at = 0; at < child_count(own.schema); ++at) {
        children.push_back(captured_inside(child, child_of(own, at)));
    }
    return WiringPortRef::structural_source(own.schema, std::move(children));
}

WiringPortRef within_child(hgraph::Wiring& child, const WiringPortRef& own, const WiringPortRef& boundary,
                           const SchemaMeta* declared) {
    if (!is_given(own, declared)) {
        return boundary;
    }
    if (is_other_struct(own.schema, declared)) {
        return captured_inside(child, own);
    }
    std::vector<WiringPortRef> children;
    children.reserve(child_count(declared));
    for (std::size_t at = 0; at < child_count(declared); ++at) {
        const auto* schema = child_schema(declared, at);
        children.push_back(within_child(child, child_of(own, at), projected_child(boundary, at, schema, unbound), schema));
    }
    return WiringPortRef::structural_source(own.schema, std::move(children));
}

bool stands_for_none(const WiringPortRef& source) {
    const auto* node = source.peered_node_or_null();
    const auto* type = node != nullptr ? node->builder.type().schema() : nullptr;
    if (type == nullptr) {
        return false;
    }
    const std::string_view name{type->name()};
    return name == never_name || name == unmatched_name;
}

void SelectedStruct::take(const SchemaMeta* given) {
    if (given != nullptr) {
        selected_ = selected_ == nullptr || selected_ == given ? given : declared_;
    }
}

void SelectedStruct::take(const GivenSource& given) {
    const auto* facts = given.facts.get();
    if (facts == nullptr) {
        take(given.source.schema);
    } else if (!facts->none) {
        take(facts->known != nullptr ? facts->known : given.source.schema);
    }
}

const SchemaMeta* SelectedStruct::common() const {
    return selected_ != nullptr && is_other_struct(selected_, declared_) ? selected_ : nullptr;
}

void CarriedStruct::take(const GivenSource& given) {
    selected_.take(given);
    const auto* facts = given.facts.get();
    carried_ = carried_ && (facts == nullptr || facts->none || facts->known == nullptr);
}

const SchemaMeta* CarriedStruct::own() const {
    const auto* shared = common();
    return shared != nullptr && carried_ ? shared : declared_;
}

GivenFactsRef CarriedStruct::facts() const {
    const auto* known = carried_ ? nullptr : common();
    if (known == nullptr && !none()) {
        return nullptr;
    }
    return std::make_shared<const GivenFacts>(GivenFacts{.known = known, .none = none()});
}

namespace {
/// Balanced pairs give the switch a fixed set of field names even when
/// the number of children is known only as the graph is built.
const SchemaMeta* pair_schema(std::span<const SelectionShape> parts) {
    if (parts.size() == 1) {
        return parts.front().transport;
    }
    const auto mid = parts.size() / 2;
    return hgraph::TypeRegistry::instance().un_named_tsb(
        {{"left", pair_schema(parts.first(mid))}, {"right", pair_schema(parts.subspan(mid))}});
}

WiringPortRef paired(const SchemaMeta* schema, std::span<WiringPortRef> parts) {
    if (parts.size() == 1) {
        return std::move(parts.front());
    }
    const auto mid = parts.size() / 2;
    return WiringPortRef::structural_source(schema, {paired(child_schema(schema, 0), parts.first(mid)),
                                                       paired(child_schema(schema, 1), parts.subspan(mid))});
}

WiringPortRef position(WiringPortRef source, std::size_t count, std::size_t at) {
    while (count > 1) {
        const auto mid = count / 2;
        const bool right = at >= mid;
        source = child_of(source, right ? 1 : 0);
        count = right ? count - mid : mid;
        if (right) {
            at -= mid;
        }
    }
    return source;
}

/// TIME-9a.1: transport and whole-value admission ask about the same
/// alternatives. Only transport needs to know whether all fields travel.
struct Alternatives {
    CarriedStruct selected;
    const std::vector<GivenSource>& sources;

    Alternatives(const SchemaMeta* declared, const std::vector<GivenSource>& inputs)
        : selected{declared}, sources(inputs) {
        for (const auto& source : sources) {
            selected.take(source);
        }
    }

    bool all_carry(const SchemaMeta* schema) const {
        return std::ranges::all_of(sources, [schema](const auto& source) {
            return (source.facts && source.facts->none) || source.source.schema == schema;
        });
    }

    std::optional<std::vector<GivenSource>> at_key(const hgraph::ValueView& key) const {
        std::vector<GivenSource> parts;
        for (const auto& source : sources) {
            if (!part_candidates(source.facts, key, parts)) {
                return std::nullopt;
            }
        }
        return parts;
    }

    std::vector<GivenSource> at_position(const SchemaMeta* schema, std::size_t at) const {
        std::vector<GivenSource> parts;
        for (const auto& source : sources) {
            if (!source.facts || !source.facts->none) {
                parts.push_back(given_child(source, at, schema));
            }
        }
        return parts;
    }
};

bool nested_abstract(const SchemaMeta* schema) {
    if (schema->kind == TSTypeKind::TSD || schema->is_unbounded_tsl()) {
        const auto* element = schema->element_ts();
        return is_abstract(element) || nested_abstract(element);
    }
    for (std::size_t at = 0; at < child_count(schema); ++at) {
        const auto* child = child_schema(schema, at);
        if (is_abstract(child) || nested_abstract(child)) {
            return true;
        }
    }
    return false;
}
} // namespace

void check_crossing(const GivenSource& given) {
    if (nested_abstract(given.source.schema)) {
        fail_uncoded("capture or reduction of a struct with nested abstract fields is not written yet",
                     std::source_location::current());
    }
}

SelectionShape SelectionShape::join(const SchemaMeta* declared, const std::vector<GivenSource>& sources) {
    const Alternatives choices{declared, sources};
    const auto& selected = choices.selected;
    const auto* own = selected.own();
    SelectionShape shape{declared, own, own, selected.facts(), {}};
    if (selected.none() || !open_schema(own)) {
        return shape;
    }
    if (own->kind == TSTypeKind::TSD || own->is_unbounded_tsl()) {
        std::vector<hgraph::Value> names;
        for (const auto& source : sources) {
            const auto& facts = source.facts;
            if (facts && facts->none) {
                continue;
            }
            if (!facts || !facts->parts) {
                return {declared, own, own, {}, {}};
            }
            // TIME-9a.1: the switch can carry a known position even when
            // a moving write leaves the full collection unknown.
            shape.open_parts = shape.open_parts || facts->open_parts || facts->has_moving_parts();
            if (facts->present) {
                shape.present = facts->present;
            }
            for (const auto& [key, part] : *facts->parts) {
                if (key.has_value() && std::ranges::none_of(names, [&](const auto& prior) {
                        return prior.equals(key.view());
                    })) {
                    names.push_back(key);
                }
            }
        }
        shape.children.push_back({own, own, own, {}, {}});
        for (auto& key : names) {
            if (auto parts = choices.at_key(key.view())) {
                shape.children.push_back(join(own->element_ts(), *parts));
                shape.keys.push_back(std::move(key));
            } else {
                shape.open_parts = true;
            }
        }
        shape.transport = pair_schema(shape.children);
    } else if (child_count(own)) {
        for (std::size_t at = 0; at < child_count(own); ++at) {
            shape.children.push_back(join(child_schema(own, at), choices.at_position(own, at)));
        }
        // Leave a plain selection on its original single terminal.
        if (std::ranges::all_of(shape.children, [](const auto& child) {
                return child.declared == child.own && !child.facts && child.children.empty();
            })) {
            shape.children.clear();
        } else {
            shape.transport = pair_schema(shape.children);
        }
    }
    return shape;
}

WiringPortRef SelectionShape::pack(hgraph::Wiring& wiring, GivenSource source) const {
    if (own != declared && source.facts && source.facts->none) {
        auto silent = struct_wiring(own).never(wiring);
        source.source = stands_for_none(source.source) ? silent : none_as(source.source, silent);
    }
    if (children.empty()) {
        return declared_view(source.source, own);
    }
    std::vector<WiringPortRef> parts;
    for (std::size_t at = 0; at < children.size(); ++at) {
        if (own->kind == TSTypeKind::TSD || own->is_unbounded_tsl()) {
            if (at == 0) {
                parts.push_back(source.source);
            } else if (auto entry = given_at_key(wiring, source.facts, keys[at - 1].view())) {
                parts.push_back(children[at].pack(wiring, *entry));
            } else {
                parts.push_back(WiringPortRef::null_source(children[at].transport));
            }
        } else {
            parts.push_back(children[at].pack(wiring, given_child(source, at, own)));
        }
    }
    return paired(transport, parts);
}

GivenSource SelectionShape::unpack(const WiringPortRef& source, const Sample& sample, bool several, i64 index) const {
    if (children.empty()) {
        return {sample(source, index), facts};
    }
    std::vector<GivenSource> parts;
    for (std::size_t at = 0; at < children.size(); ++at) {
        parts.push_back(children[at].unpack(position(source, children.size(), at), sample, false,
                                             several ? static_cast<i64>(at) : index));
    }
    if (own->kind == TSTypeKind::TSD || own->is_unbounded_tsl()) {
        auto entries = std::make_shared<GivenParts>();
        for (std::size_t at = 0; at < keys.size(); ++at) {
            entries->emplace_back(keys[at], std::move(parts[at + 1]));
        }
        return {parts.front().source, std::make_shared<const GivenFacts>(
            GivenFacts{.parts = std::move(entries), .open_parts = open_parts, .present = present})};
    }
    return structural_given(own, std::move(parts));
}

void not_carried(const SchemaMeta* known, std::source_location where) {
    fail_uncoded("a " + named(known) + " that a moving key or index selects is not read as one yet", where);
}

bool struct_is(const SchemaMeta* own, const SchemaMeta* asked, std::source_location where) {
    if (!is_struct(own) || !is_struct(asked)) {
        throw std::logic_error("hglrt: a test of what is no struct's connection");
    }
    if (inherits_from(own, asked)) {
        return true;
    }
    if (is_abstract(own) && (is_abstract(asked) || inherits_from(asked, own))) {
        fail(codes::struct_unknown,
             "a connection of " + named(own) + " does not say whether it is a " + named(asked), where);
    }
    return false;
}

void check_whole(const WiringPortRef& own, std::source_location where) {
    if (open_source(own)) {
        fail(codes::struct_unknown, "a connection of " + named(own.schema) + " has no whole value to give", where);
    }
    if (open_schema(own.schema)) {
        fail_uncoded("the whole value of a struct with a field given as a struct that inherits from the field's is "
                     "not written yet",
                     where);
    }
}

bool part_candidates(const GivenFactsRef& facts, const hgraph::ValueView& key, std::vector<GivenSource>& into) {
    if (facts && facts->none) {
        return true;
    }
    if (!facts || !facts->parts) {
        return false;
    }
    if (facts->candidates) {
        return facts->candidates(key, into);
    }
    const auto start = into.size();
    if (key.valid()) {
        for (const auto& [name, part] : *facts->parts) {
            if (name.has_value() && name.equals(key)) {
                into.push_back(part);
            }
        }
    }
    // TIME-9a.1: a prior selection may have transported only named
    // positions. Its missing slots cannot be treated as absent values.
    return !facts->open_parts || into.size() != start;
}

namespace {
/// TIME-9a.1–3: join alternatives at the same position. Different keys
/// can have different concrete structs, even in a nested collection.
bool whole_selection(const SchemaMeta* declared, const std::vector<GivenSource>& sources) {
    const Alternatives choices{declared, sources};
    const auto& selected = choices.selected;
    if (selected.none()) {
        return true;
    }
    const auto* schema = selected.common() ? selected.common() : declared;
    if (is_abstract(schema)) {
        return false;
    }
    if (!open_schema(schema)) {
        return true;
    }
    if (schema->kind == TSTypeKind::TSD || schema->is_unbounded_tsl()) {
        const auto whole_at = [&](const hgraph::ValueView& key) {
            const auto parts = choices.at_key(key);
            return parts && whole_selection(schema->element_ts(), *parts);
        };
        bool checked_unnamed = false;
        for (const auto& source : sources) {
            const auto& facts = source.facts;
            if (facts && facts->none) {
                continue;
            }
            if (!facts || !facts->parts || facts->open_parts) {
                return false;
            }
            for (const auto& [name, part] : *facts->parts) {
                if (sources.size() == 1 && !facts->candidates) {
                    if (!whole_selection(schema->element_ts(), {part})) {
                        return false;
                    }
                } else if (name.has_value()) {
                    if (!whole_at(name.view())) {
                        return false;
                    }
                } else if (!checked_unnamed) {
                    if (!whole_at(hgraph::ValueView{})) {
                        return false;
                    }
                    checked_unnamed = true;
                }
            }
        }
        return true;
    }
    for (std::size_t at = 0; at < child_count(schema); ++at) {
        const auto* child = child_schema(schema, at);
        if (is_struct(schema) && child->kind == TSTypeKind::TSW) {
            return false;
        }
        if (open_schema(child)) {
            if (schema != declared && !choices.all_carry(schema)) {
                return false;
            }
            if (!whole_selection(child, choices.at_position(schema, at))) {
                return false;
            }
        }
    }
    return true;
}
} // namespace

bool is_whole(const GivenSource& given) {
    return whole_selection(given.source.schema, {given});
}

/// Walk the same parts as whole_selection, now following the active
/// producers. Fixed reads already resolve every overwrite at that key.
Guard concrete_guard(hgraph::Wiring& wiring, const SchemaMeta* declared, const GivenSource& source) {
    if (!open_schema(declared) || (source.facts && source.facts->none)) {
        return std::nullopt;
    }
    Guard held;
    const auto* schema = source.source.schema;
    if (is_other_struct(schema, declared)) {
        held = struct_wiring(schema).incomplete(wiring, source.source);
    }
    const auto add = [&](const SchemaMeta* child, const GivenSource& part) {
        held = combine_guards(wiring, held, concrete_guard(wiring, child, part));
    };
    for (std::size_t at = 0; at < child_count(schema); ++at) {
        const auto* child = child_schema(schema, at);
        if (open_schema(child)) {
            add(child, given_child(source, at, schema));
        }
    }
    const auto& facts = source.facts;
    if (facts && facts->parts) {
        const auto guard_part = [&](const hgraph::ValueView& name, const GivenSource& value,
                                    const MovingPart* moving = nullptr) {
            auto guard = concrete_guard(wiring, schema->element_ts(), value);
            if (guard && facts->present) {
                guard = selected_guard(wiring, facts->present(wiring, source.source, name, moving), guard);
            }
            if (moving) {
                guard = selected_guard(wiring, moving->active, guard);
            }
            held = combine_guards(wiring, held, guard);
        };
        for (const auto& [name, part] : *facts->parts) {
            if (!facts->lookup) {
                guard_part(name.view(), given_part(*facts, part));
            } else if (name.has_value()) {
                if (auto current = given_at_key(wiring, facts, name.view())) {
                    guard_part(name.view(), *current);
                }
            }
        }
        if (facts->moving_parts) {
            for (const auto& part : facts->moving_parts(wiring, facts->reach)) {
                guard_part(hgraph::ValueView{}, part.value, &part);
            }
        }
    }
    return held;
}

void register_struct_wiring(const SchemaMeta* schema, StructWiring wiring) {
    auto& kept = registered();
    const std::scoped_lock lock{kept.mutex};
    kept.of.insert_or_assign(schema, wiring);
}

const StructWiring& struct_wiring(const SchemaMeta* schema) {
    auto& kept = registered();
    const std::scoped_lock lock{kept.mutex};
    return kept.of.at(schema);
}

} // namespace hglrt::detail
