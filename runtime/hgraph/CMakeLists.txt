# libhglrt, the C++ runtime library of the HGL compiler's hgraph target
# (docs/architecture/hgraph.md, "The C++ runtime library"), and its unit tests.
#
# Built once for each hgraph SDK, against hgraph's runtime and wiring
# libraries alone. The SDK and its dependencies are found through
#
#   HGL_HGRAPH_SDK   the SDK's install prefix (scripts/provision-hgraph-sdk.sh)
#   HGL_HGRAPH_DEPS  the prefix of the SDK's dependencies
#
# given as cache variables or, failing that, in the environment. The SDK's
# stamp, hgl-sdk.txt, must name
#
#   HGL_HGRAPH_TAG     the hgraph tag (default: this repository's HGRAPH_TAG)
#   HGL_HGRAPH_COMMIT  the commit it is locked to (default: HGRAPH_COMMIT)
#
# and `arrow=off`, each on one line; empty, with no pin beside the sources,
# checks no identity. hgraph's package and its dependencies are found in
# these two prefixes only.
# Options:
#
#   BUILD_TESTING    the unit tests (default ON), which need doctest
#   HGLRT_SANITIZE   the library and its tests built with the address and
#                    undefined-behaviour sanitizers (default OFF)
#
# The compiler is GCC 15 or later on Linux and Apple clang 21 or later on
# macOS, as the SDK's is (scripts/provision-hgraph-sdk.sh).
#
# What it gives: the shared library `libhglrt.so` (`libhglrt.dylib` on
# macOS; target `hglrt`, also `hglrt::hglrt`), whose one header for
# generated code is <hglrt/hglrt.h>, and a CMake package of it, in the
# build tree and where it is installed.
cmake_minimum_required(VERSION 3.25)

project(hglrt VERSION 0.1.0 LANGUAGES CXX)

set(HGL_HGRAPH_SDK "$ENV{HGL_HGRAPH_SDK}" CACHE PATH "The hgraph SDK's install prefix")
set(HGL_HGRAPH_DEPS "$ENV{HGL_HGRAPH_DEPS}" CACHE PATH "The prefix of the hgraph SDK's dependencies")
option(HGLRT_SANITIZE "Build with the address and undefined-behaviour sanitizers" OFF)

# Each is tested as a string, never with `if(VALUE)`: CMake's `if` takes a
# path ending in `-NOTFOUND` as false, and such a directory is as good as any
# (hgl-compiler#1804).
if("${HGL_HGRAPH_SDK}" STREQUAL "" OR "${HGL_HGRAPH_DEPS}" STREQUAL "")
    message(FATAL_ERROR "HGL_HGRAPH_SDK and HGL_HGRAPH_DEPS must name the hgraph SDK and its dependencies")
endif()
if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU" AND CMAKE_CXX_COMPILER_VERSION VERSION_LESS 15)
    message(FATAL_ERROR "libhglrt needs GCC 15 or later; ${CMAKE_CXX_COMPILER} is GCC ${CMAKE_CXX_COMPILER_VERSION}")
endif()
if(CMAKE_CXX_COMPILER_ID STREQUAL "AppleClang" AND CMAKE_CXX_COMPILER_VERSION VERSION_LESS 21)
    message(FATAL_ERROR
        "libhglrt needs Apple clang 21 or later; ${CMAKE_CXX_COMPILER} is Apple clang ${CMAKE_CXX_COMPILER_VERSION}")
endif()

# The SDK's identity: the hgraph tag and commit this runtime is written
# for, as hgl-sdk.txt (scripts/provision-hgraph-sdk.sh) records what was
# built. An SDK of the tag built from another commit is refused.
foreach(pin TAG COMMIT)
    set(HGL_HGRAPH_${pin} "" CACHE STRING "The hgraph ${pin} the SDK's hgl-sdk.txt must name")
    set(pin_file "${CMAKE_CURRENT_SOURCE_DIR}/../../HGRAPH_${pin}")
    if(HGL_HGRAPH_${pin} STREQUAL "" AND EXISTS "${pin_file}")
        file(READ "${pin_file}" pinned)
        string(STRIP "${pinned}" pinned)
        set(HGL_HGRAPH_${pin} "${pinned}")
    endif()
endforeach()
if(NOT HGL_HGRAPH_TAG STREQUAL "" OR NOT HGL_HGRAPH_COMMIT STREQUAL "")
    set(sdk_stamp "${HGL_HGRAPH_SDK}/hgl-sdk.txt")
    if(NOT EXISTS "${sdk_stamp}")
        message(FATAL_ERROR "${HGL_HGRAPH_SDK} holds no hgl-sdk.txt: it is no SDK provisioned for hgraph "
            "${HGL_HGRAPH_TAG} at ${HGL_HGRAPH_COMMIT}")
    endif()
    # Each field the identity takes is on one physical line of the stamp, the
    # line `FIELD=VALUE` with the value wanted, compared as text: a second
    # line of the field, blank or not, refuses, and the text is read whole,
    # not as a CMake list, so a `;` in a line divides nothing. A stamp is lines
    # ended by LF: one holding a NUL or CR byte is refused whole, as every
    # reader of it refuses one (scripts/tests/sdk-stamps.txt). CMake's string
    # matching would stop at a NUL, so the bytes are looked at first: read as
    # hex digits, split into a list of one pair per byte, and looked up. Each
    # step is linear in the stamp's length, with no backtracking, so a long
    # line is read as any other (a whole-text pattern overflowed CMake's
    # stack on a stamp of some tens of kilobytes).
    file(READ "${sdk_stamp}" stamp_hex HEX)
    string(REGEX REPLACE "(..)" "\\1;" stamp_bytes "${stamp_hex}")
    list(FIND stamp_bytes 00 stamp_nul)
    list(FIND stamp_bytes 0d stamp_cr)
    if(NOT stamp_nul EQUAL -1 OR NOT stamp_cr EQUAL -1)
        message(FATAL_ERROR "the hgraph SDK in ${HGL_HGRAPH_SDK} has a NUL or CR byte in hgl-sdk.txt, not one "
            "LF-ended line per field: it is not hgraph ${HGL_HGRAPH_TAG} at ${HGL_HGRAPH_COMMIT}, built without "
            "Arrow")
    endif()
    file(READ "${sdk_stamp}" stamp_text)
    set(stamp_text "\n${stamp_text}\n")
    set(wanted_fields arrow)
    set(wanted_arrow off)
    if(NOT HGL_HGRAPH_TAG STREQUAL "")
        list(APPEND wanted_fields tag)
        set(wanted_tag "${HGL_HGRAPH_TAG}")
    endif()
    if(NOT HGL_HGRAPH_COMMIT STREQUAL "")
        list(APPEND wanted_fields commit)
        set(wanted_commit "${HGL_HGRAPH_COMMIT}")
    endif()
    foreach(field IN LISTS wanted_fields)
        string(REGEX MATCHALL "\n${field}=" field_lines "${stamp_text}")
        list(LENGTH field_lines field_count)
        string(FIND "${stamp_text}" "\n${field}=${wanted_${field}}\n" at)
        if(NOT field_count EQUAL 1 OR at EQUAL -1)
            message(FATAL_ERROR "the hgraph SDK in ${HGL_HGRAPH_SDK} has ${field_count} `${field}=` lines in "
                "hgl-sdk.txt, not one `${field}=${wanted_${field}}`: it is not hgraph ${HGL_HGRAPH_TAG} at "
                "${HGL_HGRAPH_COMMIT}, built without Arrow")
        endif()
    endforeach()
endif()

# hgraph's package finds fmt, spdlog and simdjson in the dependency
# prefix, and would fetch a missing one: none may be missing. Each package
# is the checked prefix's own, `PREFIX/lib/cmake/NAME`, as the provisioner
# installs it, and no other: not one cached by an earlier configure of
# another SDK, not one given on the command line, and not another SDK's
# below the checked one. Each `NAME_DIR` is set to that directory before
# `find_package`, and what it found is checked after it, as are the
# libraries the linked targets import, each of which must be in its
# prefix's own `lib`.
include(cmake/hglrtPaths.cmake)
_hglrt_real_path("${HGL_HGRAPH_SDK}" sdk_prefix)
_hglrt_real_path("${HGL_HGRAPH_DEPS}" deps_prefix)
# Where each prefix's headers are, which the CMake package holds them to.
_hglrt_real_path("${sdk_prefix}/include" sdk_include)
_hglrt_real_path("${deps_prefix}/include" deps_include)
# Each package's prefix, kept whole beside its name: a prefix may hold `=`.
set(hglrt_packages hgraph fmt spdlog simdjson)
set(hglrt_prefix_hgraph "${sdk_prefix}")
foreach(package fmt spdlog simdjson)
    set(hglrt_prefix_${package} "${deps_prefix}")
endforeach()
foreach(package IN LISTS hglrt_packages)
    set(package_dir "${hglrt_prefix_${package}}/lib/cmake/${package}")
    if(NOT IS_DIRECTORY "${package_dir}")
        message(FATAL_ERROR "${hglrt_prefix_${package}} holds no ${package} package in lib/cmake/${package}")
    endif()
    if(DEFINED CACHE{${package}_DIR} AND NOT "$CACHE{${package}_DIR}" STREQUAL "${package_dir}")
        message(STATUS "${package}_DIR $CACHE{${package}_DIR} is not ${package_dir}: that is taken")
    endif()
    # FORCE: a cached or given value is replaced, not kept.
    set(${package}_DIR "${package_dir}" CACHE PATH "The ${package} package of the checked prefix" FORCE)
endforeach()
list(PREPEND CMAKE_PREFIX_PATH "${HGL_HGRAPH_SDK}" "${HGL_HGRAPH_DEPS}")
set(HGRAPH_FETCH_MISSING_DEPENDENCIES OFF CACHE BOOL "hgraph's dependencies come from HGL_HGRAPH_DEPS")
find_package(hgraph CONFIG REQUIRED PATHS "${HGL_HGRAPH_SDK}" NO_DEFAULT_PATH)
# What was found is compared, resolved, with the exact directories under
# each canonical prefix, unresolved: a `lib` or package directory that is a
# symlink to anywhere else, another SDK's included, refuses.
foreach(package IN LISTS hglrt_packages)
    if(${package}_DIR)
        _hglrt_real_path("${${package}_DIR}" found)
        set(wanted "${hglrt_prefix_${package}}/lib/cmake/${package}")
        if(NOT found STREQUAL wanted)
            message(FATAL_ERROR "${package} was found in ${found}, not in ${wanted}")
        endif()
    endif()
endforeach()
# The libraries the runtime links: each must resolve to a file in its
# prefix's own `lib`, where a versioned library's link may lead. CMake
# takes a target's library for a build configuration from
# `IMPORTED_LOCATION_<CONFIG>` of the configuration itself, of one its
# `MAP_IMPORTED_CONFIG_<CONFIG>` names, or of one the target imports, or
# from `IMPORTED_LOCATION`: every one of these, for every configuration
# this build may take and the usual ones, is looked at. A single-config
# build with no build type takes the configuration NOCONFIG, and every
# configuration's mapping is followed, so an implicit one is too. The
# libraries are looked at again each time the runtime is linked, below.
set(hglrt_library_dir_hgraph "${sdk_prefix}/lib")
set(hglrt_library_dir_fmt "${deps_prefix}/lib")
set(hglrt_active_configurations ${CMAKE_CONFIGURATION_TYPES} ${CMAKE_BUILD_TYPE})
get_property(hglrt_multi_config GLOBAL PROPERTY GENERATOR_IS_MULTI_CONFIG)
if(NOT hglrt_multi_config AND "${CMAKE_BUILD_TYPE}" STREQUAL "")
    list(APPEND hglrt_active_configurations NOCONFIG)
endif()
string(TOUPPER "${hglrt_active_configurations}" hglrt_active_configurations)
foreach(target hgraph::runtime hgraph::wiring fmt::fmt)
    string(REGEX REPLACE "::.*" "" package "${target}")
    set(library_dir "${hglrt_library_dir_${package}}")
    # Each property is read with `get_property`, which gives an unset one as
    # empty, and tested as a string, never with `if(VALUE)`: a configuration
    # may be named `OFF`, `NO` or `FALSE`, which `if` takes as false. An
    # empty mapping names no configuration (CMake then takes
    # `IMPORTED_LOCATION`, which is looked at in any case).
    get_property(imported TARGET ${target} PROPERTY IMPORTED_CONFIGURATIONS)
    # However the list spells one, CMake reads its properties in upper case.
    string(TOUPPER "${imported}" imported)
    set(configurations ${hglrt_active_configurations} DEBUG RELEASE RELWITHDEBINFO MINSIZEREL NOCONFIG)
    list(APPEND configurations ${imported})
    list(REMOVE_DUPLICATES configurations)
    foreach(configuration IN LISTS configurations)
        get_property(mapped TARGET ${target} PROPERTY MAP_IMPORTED_CONFIG_${configuration})
        string(TOUPPER "${mapped}" mapped)
        list(APPEND configurations ${mapped})
    endforeach()
    list(REMOVE_DUPLICATES configurations)
    set(properties IMPORTED_LOCATION)
    foreach(configuration IN LISTS configurations)
        list(APPEND properties "IMPORTED_LOCATION_${configuration}")
    endforeach()
    set(locations)
    foreach(property IN LISTS properties)
        get_property(location TARGET ${target} PROPERTY ${property})
        if(NOT "${location}" STREQUAL "")
            list(APPEND locations "${location}")
        endif()
    endforeach()
    list(LENGTH locations count)
    if(count EQUAL 0)
        message(FATAL_ERROR "${target} imports no library from ${library_dir}")
    endif()
    foreach(location IN LISTS locations)
        _hglrt_real_path("${location}" library)
        cmake_path(GET library PARENT_PATH directory)
        if(NOT directory STREQUAL library_dir)
            message(FATAL_ERROR "${target} imports ${library}, not a library in ${library_dir}")
        endif()
    endforeach()
endforeach()

# What each target of hgraph's and its dependencies' imports here, which the
# CMake package holds a consumer's imports to (hgl-compiler#1805).
set(_hglrt_sdk "${sdk_prefix}")
set(_hglrt_deps "${deps_prefix}")
include(cmake/hglrtImports.cmake)
_hglrt_record_imports(hglrt_recorded_imports)

include(GNUInstallDirs)

add_library(hglrt SHARED
    src/application.cpp
    src/buffer_pool.cpp
    src/bytes.cpp
    src/capabilities.cpp
    src/capture.cpp
    src/channels.cpp
    src/checked.cpp
    src/collections.cpp
    src/composing.cpp
    src/control.cpp
    src/conversions.cpp
    src/crossing.cpp
    src/failure.cpp
    src/formatting.cpp
    src/host.cpp
    src/key_sets.cpp
    src/list_endpoints.cpp
    src/made.cpp
    src/map_entries.cpp
    src/output.cpp
    src/record.cpp
    src/scalar.cpp
    src/service_channels.cpp
    src/services.cpp
    src/slices.cpp
    src/temporal.cpp
    src/tenors.cpp
    src/testing.cpp
    src/text.cpp
    src/timing.cpp
    src/value_text.cpp
    src/windows.cpp
)
add_library(hglrt::hglrt ALIAS hglrt)
# Abseil's Cord (hgl-compiler#2823), used by src/bytes.cpp alone and compiled with its compiler, standard and
# sanitizers: a packaged one reports false errors in a sanitized program. sources.txt names the files that a Cord
# needs, in a build without NDEBUG too, whose mutex looks for deadlocks.
#
# Objects and not an archive: hgl confines CMake's searches, which then finds `ar` beside the compiler alone, and a
# compiler may be a wrapper in a directory of its own. Hidden, so that the library exports none of their names and a
# program that brings an Abseil of its own shares nothing with this one.
set(abseil "${CMAKE_CURRENT_SOURCE_DIR}/third_party/abseil")
file(STRINGS "${abseil}/sources.txt" abseil_sources)
list(TRANSFORM abseil_sources PREPEND "${abseil}/")
find_package(Threads REQUIRED)
add_library(hglrt_abseil OBJECT ${abseil_sources})
# SYSTEM: Abseil's headers do not pass this library's own warnings.
target_include_directories(hglrt_abseil SYSTEM PUBLIC "${abseil}")
target_compile_features(hglrt_abseil PUBLIC cxx_std_23)
set_target_properties(hglrt_abseil PROPERTIES
    POSITION_INDEPENDENT_CODE ON CXX_VISIBILITY_PRESET hidden VISIBILITY_INLINES_HIDDEN ON)
target_sources(hglrt PRIVATE $<TARGET_OBJECTS:hglrt_abseil>)
target_include_directories(hglrt SYSTEM PRIVATE "${abseil}")
# What Abseil's headers define inline is hidden as its files are.
set_source_files_properties(src/bytes.cpp PROPERTIES COMPILE_OPTIONS "-fvisibility=hidden")
# With the address sanitizer, which HGL_CPP_FLAGS may ask for as well as HGLRT_SANITIZE, Abseil hides a Cord's octets
# before they have a value. An optimising GCC takes that for a read of them.
if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU")
    set_property(SOURCE src/bytes.cpp APPEND PROPERTY COMPILE_OPTIONS "-Wno-maybe-uninitialized")
endif()
target_link_libraries(hglrt PRIVATE Threads::Threads)
if(APPLE)
    target_link_libraries(hglrt PRIVATE "-framework CoreFoundation")
endif()
target_include_directories(hglrt PUBLIC
    "$<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>"
    "$<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>"
)
target_compile_features(hglrt PUBLIC cxx_std_23)
# Only hgraph's runtime and wiring: `hgraph::core` would bring its standard
# library, which generated code does not use (docs/hgraph-target.md).
target_link_libraries(hglrt PUBLIC hgraph::runtime hgraph::wiring fmt::fmt)
# The library files the linked targets resolve to for the configuration
# being built, `$<TARGET_FILE:...>`, are checked as above as part of every
# link of a target that links them (PRE_LINK): a library's link changed
# since the last build, even to an older file, is followed again.
file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/hglrt-check-linked.cmake"
    "include([==[${CMAKE_CURRENT_SOURCE_DIR}/cmake/hglrtPaths.cmake]==])\n" [=[
foreach(library IN LISTS LIBRARIES)
    _hglrt_real_path("${library}" resolved)
    cmake_path(GET resolved PARENT_PATH directory)
    if(NOT directory STREQUAL DIRECTORY)
        message(FATAL_ERROR "the runtime links ${resolved}, not a library in ${DIRECTORY}")
    endif()
endforeach()
]=])
function(hglrt_check_linked target)
    add_custom_command(TARGET ${target} PRE_LINK
        COMMAND "${CMAKE_COMMAND}"
            "-DLIBRARIES=$<TARGET_FILE:hgraph::runtime>$<SEMICOLON>$<TARGET_FILE:hgraph::wiring>"
            "-DDIRECTORY=${sdk_prefix}/lib"
            -P "${CMAKE_CURRENT_BINARY_DIR}/hglrt-check-linked.cmake"
        COMMAND "${CMAKE_COMMAND}" "-DLIBRARIES=$<TARGET_FILE:fmt::fmt>" "-DDIRECTORY=${deps_prefix}/lib"
            -P "${CMAKE_CURRENT_BINARY_DIR}/hglrt-check-linked.cmake"
        VERBATIM)
endfunction()
hglrt_check_linked(hglrt)
# Installed, the library finds the SDK and its dependencies where it was
# built against them. (The SDK's own libraries find theirs in the
# dependency prefix: the provisioning script gives them that path.)
set_target_properties(hglrt PROPERTIES INSTALL_RPATH_USE_LINK_PATH ON)

# This repository's own C++ has every warning, as errors.
set(HGLRT_WARNINGS -Wall -Wextra -Werror)
target_compile_options(hglrt PRIVATE ${HGLRT_WARNINGS})

if(HGLRT_SANITIZE)
    set(HGLRT_SANITIZERS -fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer)
    target_compile_options(hglrt PUBLIC ${HGLRT_SANITIZERS})
    target_link_options(hglrt PUBLIC ${HGLRT_SANITIZERS})
    target_compile_options(hglrt_abseil PRIVATE ${HGLRT_SANITIZERS})
endif()

# The package of the library, for a build of generated code: from the build
# tree, `-Dhglrt_DIR=<build>`; where it is installed, under its prefix.
include(CMakePackageConfigHelpers)
configure_package_config_file(cmake/hglrtConfig.cmake.in "${CMAKE_CURRENT_BINARY_DIR}/hglrtConfig.cmake"
    INSTALL_DESTINATION "${CMAKE_INSTALL_LIBDIR}/cmake/hglrt"
)
configure_file(cmake/hglrtImports.cmake "${CMAKE_CURRENT_BINARY_DIR}/hglrtImports.cmake" COPYONLY)
configure_file(cmake/hglrtPaths.cmake "${CMAKE_CURRENT_BINARY_DIR}/hglrtPaths.cmake" COPYONLY)
write_basic_package_version_file("${CMAKE_CURRENT_BINARY_DIR}/hglrtConfigVersion.cmake"
    COMPATIBILITY ExactVersion
)
export(TARGETS hglrt NAMESPACE hglrt:: FILE "${CMAKE_CURRENT_BINARY_DIR}/hglrtTargets.cmake")
install(TARGETS hglrt EXPORT hglrtTargets)
install(DIRECTORY include/ TYPE INCLUDE)
install(EXPORT hglrtTargets NAMESPACE hglrt:: DESTINATION "${CMAKE_INSTALL_LIBDIR}/cmake/hglrt")
install(FILES
    "${CMAKE_CURRENT_BINARY_DIR}/hglrtConfig.cmake"
    "${CMAKE_CURRENT_BINARY_DIR}/hglrtConfigVersion.cmake"
    "${CMAKE_CURRENT_BINARY_DIR}/hglrtImports.cmake"
    "${CMAKE_CURRENT_BINARY_DIR}/hglrtPaths.cmake"
    DESTINATION "${CMAKE_INSTALL_LIBDIR}/cmake/hglrt"
)

include(CTest)
if(BUILD_TESTING)
    # doctest, the unit-test framework: a package where one is installed,
    # otherwise its release, fetched.
    find_package(doctest 2.5 CONFIG QUIET)
    if(NOT doctest_FOUND)
        include(FetchContent)
        set(DOCTEST_NO_INSTALL ON CACHE BOOL "doctest is a test dependency of libhglrt")
        FetchContent_Declare(doctest
            URL https://github.com/doctest/doctest/archive/refs/tags/v2.5.3.tar.gz
            URL_HASH SHA256=174ebc4e769928959614789c5b4e9c3d0a0f81a62bb608756b127bfebfb21331
            SYSTEM
        )
        FetchContent_MakeAvailable(doctest)
    endif()

    add_executable(hglrt_tests
        tests/main.cpp
        tests/abseil_tests.cpp
        tests/any_diamond_tests.cpp
        tests/any_equality_tests.cpp
        tests/any_tests.cpp
        tests/application_tests.cpp
        tests/arrivals_tests.cpp
        tests/buffer_pool_tests.cpp
        tests/bytes_tests.cpp
        tests/capabilities_tests.cpp
        tests/capture_tests.cpp
        tests/checked_tests.cpp
        tests/collection_operations_tests.cpp
        tests/collections_tests.cpp
        tests/composing_tests.cpp
        tests/control_tests.cpp
        tests/connector_tests.cpp
        tests/connector_token_tests.cpp
        tests/conversion_tests.cpp
        tests/endpoint_tests.cpp
        tests/failure_tests.cpp
        tests/formatting_tests.cpp
        tests/generator_tests.cpp
        tests/host_tests.cpp
        tests/keyed_dictionary_replay_tests.cpp
        tests/keyed_entries_tests.cpp
        tests/keyed_evaluation_tests.cpp
        tests/keyed_replay_tests.cpp
        tests/keyed_tests.cpp
        tests/list_endpoints_tests.cpp
        tests/list_positions_tests.cpp
        tests/list_replay_tests.cpp
        tests/made_tests.cpp
        tests/map_entries_tests.cpp
        tests/mapped_window_tests.cpp
        tests/ordered_reduce_tests.cpp
        tests/publish_crossing_deep_dicts_tests.cpp
        tests/publish_crossing_dict_tuples_tests.cpp
        tests/publish_crossing_dicts_tests.cpp
        tests/publish_crossing_growing_lists_tests.cpp
        tests/publish_crossing_list_dicts_tests.cpp
        tests/publish_crossing_lists_tests.cpp
        tests/publish_crossing_nested_dicts_tests.cpp
        tests/publish_crossing_tests.cpp
        tests/publish_crossing_tuple_dicts_tests.cpp
        tests/publish_crossing_tuples_tests.cpp
        tests/publish_tests.cpp
        tests/record_tests.cpp
        tests/references_tests.cpp
        tests/scalar_tests.cpp
        tests/scheduler_tests.cpp
        tests/service_channels_calls_tests.cpp
        tests/service_channels_sites_tests.cpp
        tests/service_channels_tests.cpp
        tests/services_streams_tests.cpp
        tests/services_tests.cpp
        tests/slices_tests.cpp
        tests/structs_nullable_tests.cpp
        tests/structs_window_tests.cpp
        tests/structs_tests.cpp
        tests/sources_tests.cpp
        tests/store_tests.cpp
        tests/temporal_tests.cpp
        tests/tenor_tests.cpp
        tests/testing_tests.cpp
        tests/text_tests.cpp
        tests/timing_tests.cpp
        tests/traces_tests.cpp
        tests/traces_window_tests.cpp
        tests/value_cases_tests.cpp
        tests/window_tests.cpp
    )
    # A copy of Abseil of its own, as the library shows none of its names: so it also is the program that brings one.
    target_sources(hglrt_tests PRIVATE $<TARGET_OBJECTS:hglrt_abseil>)
    target_include_directories(hglrt_tests SYSTEM PRIVATE "${abseil}")
    target_link_libraries(hglrt_tests PRIVATE hglrt doctest::doctest Threads::Threads)
    if(APPLE)
        target_link_libraries(hglrt_tests PRIVATE "-framework CoreFoundation")
    endif()
    # What Abseil's headers define inline is hidden as its files are.
    set_source_files_properties(tests/abseil_tests.cpp PROPERTIES COMPILE_OPTIONS "-fvisibility=hidden")
    target_compile_options(hglrt_tests PRIVATE ${HGLRT_WARNINGS})
    add_test(NAME hglrt_tests COMMAND hglrt_tests WORKING_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}")

    # What joins units in a run of the graph, much of it in real time, apart from
    # the unit tests: `ctest -L integration` runs it alone, and
    # `ctest -LE integration` leaves it out.
    add_executable(hglrt_integration_tests
        tests/main.cpp
        tests/arrivals_merge_dicts_tests.cpp
        tests/arrivals_merge_lists_tests.cpp
        tests/arrivals_merge_nested_tests.cpp
        tests/arrivals_merge_tests.cpp
        tests/connector_dict_run_tests.cpp
        tests/connector_calls_run_tests.cpp
        tests/connector_run_tests.cpp
        tests/map_entries_run_tests.cpp
        tests/replay_writer_tests.cpp
        tests/services_integration_tests.cpp
        tests/timing_run_tests.cpp)
    target_link_libraries(hglrt_integration_tests PRIVATE hglrt doctest::doctest)
    target_compile_options(hglrt_integration_tests PRIVATE ${HGLRT_WARNINGS})
    add_test(NAME hglrt_integration_tests COMMAND hglrt_integration_tests)
    set_tests_properties(hglrt_integration_tests PROPERTIES LABELS integration)

    # What `write` has flushed as it returns (OUT-2), a process for each stream,
    # as each gives its own a file (tests/output_flush.cpp). The program uses
    # POSIX descriptors.
    if(UNIX)
        add_executable(output_flush tests/output_flush.cpp)
        target_link_libraries(output_flush PRIVATE hglrt)
        target_compile_options(output_flush PRIVATE ${HGLRT_WARNINGS})
        foreach(stream out err)
            add_test(NAME output_flush_${stream} COMMAND output_flush ${stream}
                WORKING_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}")
            set_tests_properties(output_flush_${stream} PROPERTIES LABELS integration)
        endforeach()
    endif()

    # hgraph alone, with no libhglrt: the read of a window in which HGL's
    # text leads hgraph's, which windows.h guards. It fails once hgraph reads
    # as HGL does (tests/hgraph_window_read.cpp).
    add_executable(hgraph_window_read tests/hgraph_window_read.cpp)
    target_link_libraries(hgraph_window_read PRIVATE hgraph::runtime hgraph::wiring)
    hglrt_check_linked(hgraph_window_read)
    target_compile_features(hgraph_window_read PRIVATE cxx_std_23)
    target_compile_options(hgraph_window_read PRIVATE ${HGLRT_WARNINGS})
    if(HGLRT_SANITIZE)
        target_compile_options(hgraph_window_read PRIVATE ${HGLRT_SANITIZERS})
        target_link_options(hgraph_window_read PRIVATE ${HGLRT_SANITIZERS})
    endif()
    add_test(NAME hgraph_window_read COMMAND hgraph_window_read)

    # Nothing of hgraph's standard library and nothing of Arrow, included or
    # linked (docs/hgraph-target.md). The include set of the public headers is
    # preprocessed, its "object" the preprocessed text, so that every header
    # it brings in at any depth is checked.
    add_library(hglrt_include_set OBJECT tests/include_set.cpp)
    target_link_libraries(hglrt_include_set PRIVATE hglrt)
    # Clang would warn that `-c` goes unused, as `-E` stops before compiling.
    target_compile_options(hglrt_include_set PRIVATE -E $<$<CXX_COMPILER_ID:AppleClang,Clang>:-Qunused-arguments>)
    # The libraries a binary needs are read with readelf from an ELF
    # binary's dynamic section, and with otool from a Mach-O binary's load
    # commands on macOS.
    if(APPLE)
        find_program(HGLRT_OTOOL otool)
        if(HGLRT_OTOOL)
            set(HGLRT_NEEDED_TOOL "-DOTOOL=${HGLRT_OTOOL}")
        endif()
    elseif(CMAKE_READELF)
        set(HGLRT_NEEDED_TOOL "-DREADELF=${CMAKE_READELF}")
    endif()
    if(HGLRT_NEEDED_TOOL)
        add_test(NAME hglrt_takes_no_stdlib
            COMMAND "${CMAKE_COMMAND}"
                "-DPREPROCESSED=$<TARGET_OBJECTS:hglrt_include_set>"
                "-DSOURCE_DIR=${CMAKE_CURRENT_SOURCE_DIR}"
                "-DNM=${CMAKE_NM}"
                "-DLIBRARY=$<TARGET_FILE:hglrt>"
                "${HGLRT_NEEDED_TOOL}"
                "-DBINARIES=$<TARGET_FILE:hglrt>$<SEMICOLON>$<TARGET_FILE:hglrt_tests>$<SEMICOLON>$<TARGET_FILE:hglrt_integration_tests>$<SEMICOLON>$<TARGET_FILE:hgraph::runtime>$<SEMICOLON>$<TARGET_FILE:hgraph::wiring>"
                -P "${CMAKE_CURRENT_SOURCE_DIR}/cmake/check_no_stdlib.cmake")
    endif()
endif()
