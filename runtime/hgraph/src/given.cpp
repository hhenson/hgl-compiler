// What a graph knows of the struct of a connection it is given (given.h,
// TIME-9a).
#include <hglrt/given.h>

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
    if (facts == nullptr || (facts->parts == nullptr && facts->children.empty())) {
        return facts;
    }
    GivenFacts made = *facts;
    if (made.parts != nullptr) {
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

WiringPortRef within_child(hgraph::Wiring& child, const WiringPortRef& own, const WiringPortRef& boundary,
                           const SchemaMeta* declared) {
    if (!is_given(own, declared)) {
        return boundary;
    }
    if (is_other_struct(own.schema, declared)) {
        return child.capture_outer_source(own);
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

bool is_whole(const WiringPortRef& own, const GivenParts* parts) {
    if (parts == nullptr) {
        return !open_source(own);
    }
    return std::ranges::none_of(*parts, [](const auto& part) { return open_source(part.second.source); });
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
