// HGL's execution failures (failure.h).
#include "capture_run.h"
#include "instant_text.h"
#include "nested.h"

#include <hglrt/control.h>
#include <hglrt/failure.h>

#include <format>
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

static void record_failure(bool propagated, Place place) noexcept {
    ++raised;
    propagated_origin = propagated;
    if (auto* run = detail::CaptureRun::active; run && !run->pending && !run->escaping &&
        std::uncaught_exceptions() == run->in_flight) {
        run->pending = detail::CaptureRun::Raised{raised, run->current, propagated, place};
    }
}

void discard_handled_failure(std::uint64_t before) noexcept {
    // Each raise since `before` ended in the operation, one of its cleanup
    // among them, and none of them cut an evaluation short.
    contained += raised - before;
    if (auto* run = detail::CaptureRun::active; run && run->pending && run->pending->sequence > before) {
        run->pending.reset();
    }
}

void count_failure(bool propagated) noexcept {
    record_failure(propagated, {});
}

bool propagated_failure() noexcept {
    return propagated_origin;
}

Failure::Failure(hglrt::error failure, std::source_location where)
    : hgraph::ExecutionFailure(failure), place_(failure.place) {
    if (!place_.where.line()) {
        place_.where = CallSite::current.line() ? CallSite::current : where;
    }
    record_failure(error().context.has_value(), place_);
}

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
