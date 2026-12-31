// HGL's execution failures (failure.h).
#include "capture_run.h"
#include "instant_text.h"
#include "nested.h"

#include <hglrt/control.h>
#include <hglrt/failure.h>

#include <charconv>
#include <format>
#include <random>
#include <string>
#include <string_view>
#include <utility>

namespace hglrt {

error make_error(std::string message, std::optional<std::string> code) {
    return error{.code = std::move(code), .message = std::move(message), .context = std::nullopt};
}

namespace {
thread_local std::uint64_t raised = 0;
thread_local std::uint64_t contained = 0;
thread_local bool propagated_origin = false;
} // namespace

std::uint64_t failures_raised() noexcept {
    return raised;
}

std::uint64_t failures_interrupting_evaluation() noexcept {
    return raised - contained;
}

void detail::contain_evaluation_failure() noexcept {
    ++contained;
}

void discard_handled_failure(std::uint64_t before) noexcept {
    if (auto* run = detail::CaptureRun::active) {
        std::erase_if(run->raised, [before](const auto& event) { return event.sequence > before; });
        if (run->counted && run->counted->sequence > before) {
            run->counted.reset();
        }
    }
}

static void count(bool propagated) noexcept {
    ++raised;
    propagated_origin = propagated;
}

void count_failure(bool propagated) noexcept {
    count(propagated);
    if (auto* run = detail::CaptureRun::active; run && !run->escaping) {
        run->counted = detail::CaptureRun::Raised{raised, run->current, propagated, {}};
    }
}

namespace {
/// What the code of a numbered error begins with. ERR-16 lets a program choose
/// any text for a code, so a fixed mark could be one. This one is drawn anew by
/// each process and is in no error that a program reads.
const std::string& raise_mark() {
    static const std::string mark = [] {
        std::random_device draw;
        return std::format("\x1fhgl.raise {:08x}{:08x}{:08x}{:08x} ", draw(), draw(), draw(), draw());
    }();
    return mark;
}

/// The number of a raise, and the code that HGL gave its error.
struct Numbered {
    std::uint64_t number = 0;
    std::optional<std::string> code;
};

/// The mark, the number, and then `-` for no code or `+` and the code itself,
/// which so can hold any text.
hgraph::CanonicalError numbered(hgraph::CanonicalError stated, std::uint64_t number) {
    stated.code = std::format("{}{}{}{}", raise_mark(), number, stated.code ? '+' : '-', stated.code.value_or(""));
    return stated;
}

/// Reads what `numbered` wrote. None for any other code.
std::optional<Numbered> read_number(const std::optional<std::string>& code) {
    if (!code || !code->starts_with(raise_mark())) {
        return std::nullopt;
    }
    Numbered found;
    const char* const end = code->data() + code->size();
    const auto [rest, failed] = std::from_chars(code->data() + raise_mark().size(), end, found.number);
    if (failed != std::errc{} || rest == end) {
        return std::nullopt;
    }
    if (*rest == '+') {
        found.code.emplace(rest + 1, end);
    }
    return found;
}
} // namespace

std::optional<std::string> detail::stated_code(const std::optional<std::string>& code) {
    auto found = read_number(code);
    return found ? std::move(found->code) : code;
}

std::optional<std::uint64_t> detail::raise_number(const hgraph::CanonicalError& returned) {
    const auto found = read_number(returned.code);
    return found ? std::optional{found->number} : std::nullopt;
}

bool propagated_failure() noexcept {
    return propagated_origin;
}

/// A failure on its way into its exception, with what the SDK is given.
struct Failure::Raise {
    hgraph::CanonicalError stated;
    hgraph::CanonicalError given;
    Place place;

    Raise(const hglrt::error& failure, std::source_location where)
        : stated(failure), given(stated), place(failure.place) {
        if (!place.where.line()) {
            place.where = CallSite::current.line() ? CallSite::current : where;
        }
        const bool propagated = stated.context.has_value();
        count(propagated);
        if (auto* run = detail::CaptureRun::active; run && !run->escaping) {
            run->record({raised, run->current, propagated, place});
            given = numbered(stated, raised);
        }
    }
};

Failure::Failure(Raise raise)
    : hgraph::ExecutionFailure(std::move(raise.given)), stated_(std::move(raise.stated)), place_(raise.place) {}

Failure::Failure(hglrt::error failure, std::source_location where) : Failure(Raise{failure, where}) {}

void failed_expect(std::string_view code, std::string message, std::source_location call,
                   std::source_location declaration) {
    auto failure = make_error(std::move(message), std::string{code});
    failure.place = {call.line() ? call : declaration, declaration};
    raise(std::move(failure), declaration);
}

void fail(std::string_view code, std::string message, std::source_location where) {
    throw Failure(make_error(std::move(message), std::string{code}), where);
}

void fail_uncoded(std::string message, std::source_location where) {
    throw Failure(make_error(std::move(message)), where);
}

void raise(error failure, std::source_location where) {
    throw Failure(std::move(failure), where);
}

std::optional<error> carried_error(const std::exception& failure) {
    std::optional<error> found;
    detail::each_nested(failure, [&](const std::exception& part) {
        const auto* carried = dynamic_cast<const hgraph::ExecutionFailure*>(&part);
        if (carried == nullptr) {
            return false;
        }
        if (!found) {
            found = error::from_sdk(carried->error());
        }
        if (const auto* ours = dynamic_cast<const Failure*>(&part)) {
            found->place = ours->place();
            return true;
        }
        return false;
    });
    return found;
}

std::optional<std::source_location> raised_at(const std::exception& failure) {
    std::optional<std::source_location> found;
    detail::each_nested(failure, [&](const std::exception& part) {
        const auto* ours = dynamic_cast<const Failure*>(&part);
        if (ours == nullptr) {
            return false;
        }
        found = ours->where();
        return true;
    });
    return found;
}

std::optional<hgraph::ErrorContext> construction_context(const std::exception& failure) {
    std::optional<hgraph::ErrorContext> found;
    detail::each_nested(failure, [&](const std::exception& part) {
        const auto* construction = dynamic_cast<const detail::ConstructionFailure*>(&part);
        if (construction == nullptr) {
            return false;
        }
        found = construction->construction();
        return true;
    });
    return found;
}

std::string describe(const std::exception& failure) {
    const std::optional<error> carried = carried_error(failure);
    if (!carried.has_value()) {
        return failure.what();
    }
    std::string text =
        carried->code.has_value() ? *carried->code + ": " + carried->message : carried->message;
    if (carried->context.has_value()) {
        const hgraph::ErrorContext& context = *carried->context;
        text += std::format(" (in {}, {}, at {})", context.node, context.phase,
                            detail::instant_text(context.evaluation_time, detail::InstantFormat::failure));
    }
    if (const std::optional<hgraph::ErrorContext> construction = construction_context(failure);
        construction.has_value() && carried->context != construction) {
        text += std::format(
            " (while building {}, {}, at {})", construction->node, construction->phase,
            detail::instant_text(construction->evaluation_time, detail::InstantFormat::failure));
    }
    // The place is an HGL file's where the generated code set one with
    // `#line`; one in this library or in a test's body, which the test host
    // names by its statement, is no place of the program's, and is not said.
    if (const std::optional<std::source_location> where = raised_at(failure);
        where.has_value() && std::string_view{where->file_name()}.ends_with(".hgl")) {
        text += std::format(", raised at {}:{}", where->file_name(), where->line());
    }
    const auto guard = carried->place.expectation;
    if (guard.line() && std::string_view{guard.file_name()}.ends_with(".hgl")) {
        text += std::format(", expect at {}:{}", guard.file_name(), guard.line());
    }
    return text;
}

} // namespace hglrt
