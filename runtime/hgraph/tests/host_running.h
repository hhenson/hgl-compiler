// What the unit and integration tests of the executable test host share: a host
// run in a process of its own, and the results it wrote.
#pragma once

#include <hglrt/host.h>

#include <doctest/doctest.h>

#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <string>
#include <sys/wait.h>
#include <unistd.h>
#include <utility>
#include <vector>

namespace hglrt_host_test {

/// The lines of the results file `results`, which is then removed.
inline std::vector<std::string> lines_of(const std::filesystem::path& results) {
    std::ifstream written(results);
    std::vector<std::string> lines;
    for (std::string line; std::getline(written, line);) {
        lines.push_back(line);
    }
    written.close();
    std::filesystem::remove(results);
    return lines;
}

/// Runs the host on the tests `names` in a process of its own, which gives
/// up on a test `grace_milliseconds` after its limit: what status it ended
/// with, and the results it wrote. A test that hangs ends that process, and
/// not this one.
inline std::pair<int, std::vector<std::string>> hosted(std::vector<std::string> names,
                                                       long grace_milliseconds) {
    static int runs = 0;
    const std::filesystem::path results =
        "hglrt-host-" + std::to_string(::getpid()) + "-" + std::to_string(runs++) + ".txt";
    std::fflush(nullptr);
    const pid_t child = ::fork();
    REQUIRE(child >= 0);
    if (child == 0) {
        std::string program = "tests";
        std::string file = results.string();
        std::vector<char*> argv{program.data(), file.data()};
        for (std::string& name : names) {
            argv.push_back(name.data());
        }
        std::_Exit(hglrt::testing::detail::main_with_grace(static_cast<int>(argv.size()), argv.data(),
                                                           grace_milliseconds));
    }
    int status = 0;
    REQUIRE(::waitpid(child, &status, 0) == child);
    return {WIFEXITED(status) ? WEXITSTATUS(status) : -1, lines_of(results)};
}

} // namespace hglrt_host_test
