# Configure the real runtime project with stand-in SDK packages and link a
# small macOS consumer through an imported shared library's text stub.
cmake_minimum_required(VERSION 3.27)

# with-sdk sets this for a relocated runtime test pack. The builder's
# compiler path may only exist on the builder.
if(NOT "$ENV{HGL_RUNTIME_TESTS}" STREQUAL "")
    execute_process(COMMAND xcrun --find clang++ OUTPUT_VARIABLE CXX_COMPILER
        OUTPUT_STRIP_TRAILING_WHITESPACE COMMAND_ERROR_IS_FATAL ANY)
endif()

string(RANDOM LENGTH 12 suffix)
set(root "${CMAKE_CURRENT_BINARY_DIR}/linker-stubs-${suffix}")
set(sdk "${root}/sdk")
set(deps "${root}/deps")
set(package "${sdk}/lib/cmake/hgraph")
file(MAKE_DIRECTORY "${package}" "${root}/foreign")
# The release pack ships the runtime sources without the stamp checker
# and source-tree pins. Its parent build already validated the SDK stamp.
set(sdk_pins)
if(EXISTS "${RUNTIME_SOURCE}/../../crates/hgl_build_tool/check-sdk-stamp")
    set(sdk_pins "-DHGL_HGRAPH_TAG=${SDK_TAG}" "-DHGL_HGRAPH_COMMIT=${SDK_COMMIT}")
endif()
if(EXISTS "${SDK_STAMP}")
    file(COPY "${SDK_STAMP}" DESTINATION "${sdk}")
endif()
foreach(dependency fmt spdlog simdjson)
    file(WRITE "${deps}/lib/cmake/${dependency}/${dependency}Config.cmake" "")
endforeach()

file(WRITE "${root}/marker.cpp" "extern \"C\" int marker() { return MARKER; }\n")
file(WRITE "${root}/consumer.cpp" "extern \"C\" int marker();\nint main() { return marker() != 11; }\n")
function(make_stub directory name marker)
    set(dylib "${directory}/${name}.dylib")
    execute_process(COMMAND "${CXX_COMPILER}" "-DMARKER=${marker}" -dynamiclib
        -install_name "${dylib}" "${root}/marker.cpp" -o "${dylib}"
        COMMAND_ERROR_IS_FATAL ANY)
    execute_process(COMMAND xcrun tapi stubify "${dylib}" -o "${directory}/${name}.tbd"
        COMMAND_ERROR_IS_FATAL ANY)
endfunction()
make_stub("${sdk}/lib" recorded 11)
make_stub("${root}/foreign" foreign 22)
file(COPY_FILE "${sdk}/lib/recorded.dylib" "${deps}/lib/libfmt.dylib")
file(CREATE_LINK recorded.tbd "${sdk}/lib/selected.tbd" SYMBOLIC)

file(WRITE "${root}/consumer.cmake" [=[
function(add_stub_consumer)
    add_executable(stub_consumer "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/consumer.cpp")
    target_link_libraries(stub_consumer PRIVATE hgraph::runtime)
    hglrt_check_linked(stub_consumer)
endfunction()
cmake_language(DEFER CALL add_stub_consumer)
]=])

function(configure_case name stub_property stub mapping)
    file(WRITE "${package}/hgraphConfig.cmake" "
add_library(hgraph::runtime SHARED IMPORTED)
set_target_properties(hgraph::runtime PROPERTIES
    ENABLE_EXPORTS ON
    IMPORTED_LOCATION \"${sdk}/lib/recorded.dylib\"
    IMPORTED_LOCATION_NOCONFIG \"${sdk}/lib/recorded.dylib\"
    ${stub_property} \"${stub}\" ${mapping})
add_library(hgraph::wiring SHARED IMPORTED)
set_property(TARGET hgraph::wiring PROPERTY IMPORTED_LOCATION \"${sdk}/lib/recorded.dylib\")
add_library(fmt::fmt SHARED IMPORTED)
set_property(TARGET fmt::fmt PROPERTY IMPORTED_LOCATION \"${deps}/lib/libfmt.dylib\")
")
    execute_process(COMMAND "${CMAKE_COMMAND}" -S "${RUNTIME_SOURCE}" -B "${root}/${name}"
        -G "Unix Makefiles" "-DCMAKE_CXX_COMPILER=${CXX_COMPILER}" -DCMAKE_BUILD_TYPE=
        -DBUILD_TESTING=OFF "-DHGL_HGRAPH_SDK=${sdk}" "-DHGL_HGRAPH_DEPS=${deps}"
        ${sdk_pins} "-DCMAKE_PROJECT_INCLUDE=${root}/consumer.cmake"
        RESULT_VARIABLE result OUTPUT_VARIABLE stdout ERROR_VARIABLE stderr)
    if(name STREQUAL "recorded")
        if(NOT result STREQUAL "0")
            message(FATAL_ERROR "Recorded stub rejected:\n${stdout}\n${stderr}")
        endif()
    elseif(result STREQUAL "0" OR NOT stderr MATCHES "hgraph::runtime imports"
            OR NOT stderr MATCHES "foreign[.]tbd")
        message(FATAL_ERROR "Expected ${name} to reject the foreign stub:\n${stdout}\n${stderr}")
    endif()
endfunction()

set(mapped "MAP_IMPORTED_CONFIG_NOCONFIG Side IMPORTED_LOCATION_SIDE \"${sdk}/lib/recorded.dylib\"")
set(foreign "${root}/foreign/foreign.tbd")
configure_case(unsuffixed IMPORTED_IMPLIB "${foreign}" "")
configure_case(noconfig IMPORTED_IMPLIB_NOCONFIG "${foreign}" "")
configure_case(listed IMPORTED_IMPLIB_SIDE "${foreign}" "IMPORTED_CONFIGURATIONS Side")
configure_case(mapped IMPORTED_IMPLIB_SIDE "${foreign}" "${mapped}")
configure_case(recorded IMPORTED_IMPLIB_SIDE "${sdk}/lib/selected.tbd" "${mapped}")

execute_process(COMMAND "${CMAKE_COMMAND}" --build "${root}/recorded" --target stub_consumer
    COMMAND_ERROR_IS_FATAL ANY)
execute_process(COMMAND "${root}/recorded/stub_consumer" COMMAND_ERROR_IS_FATAL ANY)

# A link retargeted after configuration must be checked again.
file(REMOVE "${sdk}/lib/selected.tbd" "${root}/recorded/stub_consumer")
file(CREATE_LINK "${foreign}" "${sdk}/lib/selected.tbd" SYMBOLIC)
execute_process(COMMAND "${CMAKE_COMMAND}" --build "${root}/recorded" --target stub_consumer
    RESULT_VARIABLE result OUTPUT_VARIABLE stdout ERROR_VARIABLE stderr)
if(result STREQUAL "0" OR NOT stderr MATCHES "the runtime links" OR NOT stderr MATCHES "foreign[.]tbd")
    message(FATAL_ERROR "Expected relinking to reject the foreign stub:\n${stdout}\n${stderr}")
endif()
file(REMOVE_RECURSE "${root}")
