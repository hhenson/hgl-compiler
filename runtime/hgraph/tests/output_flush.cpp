// `write` with `flush: true` (output.h, OUT-2), one process per stream:
// `output_flush out` and `output_flush err`.
//
// OUT-2 has the stream flushed before `write` returns. What a finished process
// wrote does not show that: a stream flushed only as the process ends gives the
// same bytes. So each stream goes to a file through a buffer that holds
// everything written here, and a second reader opens the file as `write`
// returns.
//
// A `write` that asks for no flush may still be visible at once, so nothing is
// said of one before the next flush. The program exits with 0 where every check
// holds, and with 1, saying on the standard error it was started with which did
// not.
#include <hglrt/output.h>

#include <unistd.h>

#include <array>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iterator>
#include <string>
#include <string_view>

namespace {

/// The bytes a reader of its own finds in the file at `path` now.
std::string bytes_of(const std::string& path) {
    std::ifstream file{path, std::ios::binary};
    return {std::istreambuf_iterator<char>{file}, {}};
}

/// `bytes`, with each one that is no printable ASCII character in hexadecimal.
std::string shown(std::string_view bytes) {
    std::string text;
    for (const char byte : bytes) {
        const auto value = static_cast<unsigned char>(byte);
        std::array<char, 5> escaped{};
        std::snprintf(escaped.data(), escaped.size(), value >= 0x20 && value < 0x7f ? "%c" : "\\x%02x", value);
        text += escaped.data();
    }
    return text;
}

} // namespace

int main(int count, char** arguments) {
    const std::string_view name = count == 2 ? arguments[1] : "";
    // The standard error this was started with: `stderr` goes to a file below.
    std::FILE* report = fdopen(dup(STDERR_FILENO), "w");
    if (report == nullptr || (name != "out" && name != "err")) {
        std::fputs("usage: output_flush out|err\n", stderr);
        return EXIT_FAILURE;
    }
    const bool to_error = name == "err";
    std::FILE* const chosen = to_error ? stderr : stdout;
    std::FILE* const other = to_error ? stdout : stderr;
    const hglrt::Stream stream = to_error ? hglrt::Stream::err : hglrt::Stream::out;

    // Named for the stream: CTest may run both processes at once.
    const std::string path = "output_flush." + std::string{name} + ".chosen";
    const std::string other_path = "output_flush." + std::string{name} + ".other";
    // Standard error is unbuffered unless it is told otherwise.
    static std::array<std::array<char, 4096>, 2> buffers;
    if (std::freopen(path.c_str(), "wb", chosen) == nullptr ||
        std::freopen(other_path.c_str(), "wb", other) == nullptr ||
        std::setvbuf(chosen, buffers[0].data(), _IOFBF, buffers[0].size()) != 0 ||
        std::setvbuf(other, buffers[1].data(), _IOFBF, buffers[1].size()) != 0) {
        std::fputs("a stream was not given its file and buffer\n", report);
        return EXIT_FAILURE;
    }

    bool held = true;
    const auto check = [&](const char* when, const std::string& at, std::string_view expected) {
        const std::string found = bytes_of(at);
        if (found != expected) {
            held = false;
            std::fprintf(report, "%s: %s holds \"%s\", not \"%s\"\n", when, at.c_str(), shown(found).c_str(),
                         shown(expected).c_str());
        }
    };

    using namespace std::string_view_literals;
    // No text ends in a line feed, which would flush a stream buffered by line.
    hglrt::fn_write(hglrt::str{"B\0id "sv}, stream, false);
    hglrt::fn_write(hglrt::str{"7£"sv}, stream, true);
    check("after the first flush", path, "B\0id 7£"sv);
    hglrt::fn_write(hglrt::str{"!"sv}, stream, true);
    check("after the second flush", path, "B\0id 7£!"sv);

    // The bytes at the end, and the silence of the stream not chosen.
    std::fflush(chosen);
    std::fflush(other);
    check("at the end", path, "B\0id 7£!"sv);
    check("at the end", other_path, ""sv);
    std::fclose(report);
    return held ? EXIT_SUCCESS : EXIT_FAILURE;
}
