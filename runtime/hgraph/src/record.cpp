// The record of a test's runs (record.h), and where the host has it written.
#include "host_state.h"

#include <hglrt/record.h>
#include <hglrt/testing.h>

#include <cstddef>
#include <cstdio>
#include <format>
#include <mutex>
#include <string>
#include <string_view>
#include <utility>

namespace hglrt::testing {

namespace {

/// The results file that the runs of the test under way are written to, null
/// where none are, and the test's number in it. A test held to a time limit
/// runs on a thread of its own, so each line is written under the mutex.
struct Sink {
    std::mutex mutex;
    std::FILE* results = nullptr;
    std::size_t number = 0;
    bool written = true;
};

Sink& sink() {
    static Sink kept;
    return kept;
}

/// Writes the line `what N rest` of the test under way.
void write(std::string_view what, std::string_view rest) {
    Sink& to = sink();
    const std::lock_guard lock(to.mutex);
    if (to.results == nullptr) {
        return;
    }
    const std::string line = rest.empty() ? std::format("{} {}", what, to.number)
                                          : std::format("{} {} {}", what, to.number, rest);
    to.written = detail::write_results_line(to.results, line) && to.written;
}

} // namespace

void detail::record_runs(std::FILE* results, std::size_t number) {
    Sink& to = sink();
    const std::lock_guard lock(to.mutex);
    to.results = results;
    to.number = number;
}

bool detail::runs_recorded() {
    Sink& to = sink();
    const std::lock_guard lock(to.mutex);
    to.results = nullptr;
    return std::exchange(to.written, true);
}

detail::RunRecord::RunRecord(bool simulated) : line_(running_line.load()), on_(false) {
    if (simulated) {
        Sink& to = sink();
        const std::lock_guard lock(to.mutex);
        on_ = to.results != nullptr;
    }
}

void detail::RunRecord::begin() {
    if (on_ && !begun_) {
        begun_ = true;
        write("eval", std::to_string(line_));
    }
}

void detail::RunRecord::cell(duration after, std::string_view text) {
    if (on_) {
        begin();
        write("cell", std::format("{} {}", after.count(), escaped(text)));
    }
}

void detail::RunRecord::ended() {
    if (on_) {
        begin();
        write("ended", "");
    }
}

void detail::RunRecord::broke(const std::exception_ptr& failure) {
    if (on_) {
        begin();
        write("broke", escaped(escaping_code(failure).value_or("-")));
    }
}

} // namespace hglrt::testing
