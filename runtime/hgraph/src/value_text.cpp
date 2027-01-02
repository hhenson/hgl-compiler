// Scalar value text for the renderer in value_text.h.
#include "instant_text.h"

#include <hglrt/conversions.h>
#include <hglrt/formatting.h>
#include <hglrt/tenors.h>
#include <hglrt/value_text.h>

#include <cstddef>
#include <cstdint>
#include <format>
#include <initializer_list>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace hglrt {

namespace {
/// Whether a value on this thread was written with no text of its own.
thread_local bool missing = false;

/// `parts` with `, ` between each two.
std::string joined(const std::vector<std::string>& parts) {
    std::string text;
    for (const std::string& part : parts) {
        text += (text.empty() ? "" : ", ") + part;
    }
    return text;
}
} // namespace

std::string detail::without_text(std::string words) {
    missing = true;
    return words;
}

bool detail::text_was_missing() noexcept {
    return std::exchange(missing, false);
}

std::string detail::set_literal(const std::vector<std::string>& members) {
    // The comma tells a set of one member, and one of none, from a block (EXPR-9).
    return "{" + joined(members) + (members.size() < 2 ? ",}" : "}");
}

std::string detail::dict_literal(const std::vector<std::string>& entries) {
    return entries.empty() ? "{:}" : "{" + joined(entries) + "}";
}

std::string detail::delta_literal(std::string name,
                                  std::initializer_list<std::pair<std::string_view, std::string>> properties) {
    std::vector<std::string> parts;
    for (const auto& [property, text] : properties) {
        if (!text.empty() && text != "{,}" && text != "{:}") {
            parts.push_back(std::string{property} + ": " + text);
        }
    }
    return std::move(name) + "(" + joined(parts) + ")";
}

std::string detail::scalar_text(i64 value) {
    return hglrt::detail::number_text(value);
}

std::string detail::scalar_text(f64 value) {
    return hglrt::detail::number_text(value);
}

std::string detail::scalar_text(bool value) {
    return value ? "true" : "false";
}

std::string detail::scalar_text(const str& value) {
    std::string text = "\"";
    for (const char character : value) {
        const auto code = static_cast<unsigned char>(character);
        switch (character) {
        case '"':
            text += "\\\"";
            break;
        case '\\':
            text += "\\\\";
            break;
        case '\n':
            text += "\\n";
            break;
        case '\t':
            text += "\\t";
            break;
        case '\r':
            text += "\\r";
            break;
        default:
            if (code < 0x20 || code == 0x7f) {
                text += std::format("\\u{{{:x}}}", code);
            } else {
                text += character;
            }
        }
    }
    return text + "\"";
}

std::string detail::scalar_text(const bytes& value) {
    std::string text = "bytes(";
    const char* before = "";
    value.each_block([&](std::string_view block) {
        for (const char octet : block) {
            text += std::format("{}{}", before, static_cast<unsigned char>(octet));
            before = ", ";
        }
    });
    return text + ")";
}

std::string detail::scalar_text(date value) {
    return std::format("@{:%F}", value);
}

std::string detail::scalar_text(time value) {
    return "@" + hglrt::detail::clock_text(value.microseconds);
}

std::string detail::scalar_text(datetime value) {
    return "@" + hglrt::detail::instant_text(value, hglrt::detail::InstantFormat::compact) + "Z";
}

std::string detail::scalar_text(duration value) {
    // Every unit the value needs, largest first, with one leading sign
    // (FMT-5: `1m30s`, `1s500ms`); the default formatter already writes it.
    return std::string{hglrt::format_default(value)};
}

std::string detail::scalar_text(const civil_datetime& value) {
    const datetime local{duration{value.epoch_microseconds()}};
    return "@" + hglrt::detail::instant_text(local, hglrt::detail::InstantFormat::compact);
}

std::string detail::scalar_text(const zoned_datetime& value) {
    // TYPE-2, LEX-12: hgraph's `format_zoned_datetime` drops non-zero offset
    // seconds, so write the offset here: `±HH:MM:SS` when seconds are non-zero
    // (such as early local mean time, `-04:56:02`) and `±HH:MM` otherwise.
    return "@" + hgraph::format_civil_datetime(value.civil()) +
           hglrt::detail::offset_text(value.offset_seconds()) + "[" + std::string{value.zone().name()} + "]";
}

std::string detail::scalar_text(const timezone& value) {
    return "@[" + std::string{value.name()} + "]";
}

std::string detail::scalar_text(const zoned_time& value) {
    return "@" + hgraph::format_zoned_time(value);
}

std::string detail::scalar_text(const tenor& value) {
    return hglrt::detail::tenor_text(value);
}

} // namespace hglrt
