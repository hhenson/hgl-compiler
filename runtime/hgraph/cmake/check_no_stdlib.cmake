# Fails where libhglrt takes anything of hgraph's standard library or of
# Arrow, which the hgraph target takes nothing from (docs/hgraph-target.md), or
# where its public headers bring in hgraph's full wiring front end or
# Abseil, or it exports a name of Abseil's: the test `hglrt_takes_no_stdlib`
# runs it, with
#
#   PREPROCESSED  the include set of the library's public headers,
#                 preprocessed (tests/include_set.cpp): every header they
#                 bring in, at any depth, is named in it
#   SOURCE_DIR    runtime/hgraph, whose sources are read for an include of one
#   READELF       readelf, or on macOS OTOOL, otool; and BINARIES the
#                 library, its tests and hgraph's runtime and wiring
#                 libraries they link, whose dynamic sections (load
#                 commands, on macOS) are read for a library they need: an
#                 SDK built with Arrow fails it
#                 (scripts/provision-hgraph-sdk.sh)
#   NM, LIBRARY   nm, and the library whose exported names it reads
#
# Arrow's headers are under `arrow/`, hgraph's standard library's under
# `hgraph/lib/`, and their shared objects are `libarrow*`, `libparquet*` and
# `libhgraph_stdlib*`. The public headers take hgraph's front end for
# generated code (`hgraph/types/generated.h`) and not its full wiring front
# end, `graph_wiring.h`, which `subgraph_wiring.h` brings in. Only units
# wiring a capture need that extra header for the fixed child (ERR-8).
file(STRINGS "${PREPROCESSED}" markers REGEX "^# [0-9]+ \"")
foreach(marker IN LISTS markers)
    if(marker MATCHES "\"[^\"]*(hgraph/lib/|/arrow/|/absl/|hgraph/types/graph_wiring\\.h|hgraph/types/subgraph_wiring\\.h)[^\"]*\"")
        message(FATAL_ERROR "libhglrt's public headers bring in ${CMAKE_MATCH_0}")
    endif()
endforeach()

file(GLOB_RECURSE sources "${SOURCE_DIR}/include/*" "${SOURCE_DIR}/src/*" "${SOURCE_DIR}/tests/*")
foreach(source IN LISTS sources)
    file(STRINGS "${source}" includes REGEX "^[ \t]*#[ \t]*include[ \t]*[<\"]")
    foreach(include IN LISTS includes)
        if(include MATCHES "[<\"](hgraph/lib/|arrow/)")
            message(FATAL_ERROR "${source} includes ${include}")
        endif()
        # Abseil is one source's own, `bytes` (hgl-compiler#2823), and that of its own test.
        if(include MATCHES "[<\"]absl/" AND NOT source MATCHES "/(src/bytes|tests/abseil_tests)\\.cpp$")
            message(FATAL_ERROR "${source} includes ${include}")
        endif()
    endforeach()
endforeach()

foreach(binary IN LISTS BINARIES)
    if(OTOOL)
        # `otool -L`: the binary's own name, then each library it loads.
        execute_process(COMMAND "${OTOOL}" -L "${binary}" OUTPUT_VARIABLE needed COMMAND_ERROR_IS_FATAL ANY)
        set(needs "[^\n]*(libarrow|libparquet|libhgraph_stdlib)[^\n]*")
    else()
        execute_process(COMMAND "${READELF}" -d "${binary}" OUTPUT_VARIABLE needed COMMAND_ERROR_IS_FATAL ANY)
        set(needs "NEEDED[^\n]*(libarrow|libparquet|libhgraph_stdlib)[^\n]*")
    endif()
    if(needed MATCHES "${needs}")
        message(FATAL_ERROR "${binary} needs ${CMAKE_MATCH_0}")
    endif()
endforeach()

# The library exports no name of Abseil's: a program that brings an Abseil of its own then shares nothing with it.
if(OTOOL)
    execute_process(COMMAND "${NM}" -gU "${LIBRARY}" OUTPUT_VARIABLE exported COMMAND_ERROR_IS_FATAL ANY)
else()
    execute_process(COMMAND "${NM}" -D --defined-only "${LIBRARY}" OUTPUT_VARIABLE exported COMMAND_ERROR_IS_FATAL ANY)
endif()
# What is exported for a type of ours that names one of Abseil's would be found too.
if(exported MATCHES "[^\n]*(4absl|AbslInternal)[^\n]*")
    message(FATAL_ERROR "${LIBRARY} exports ${CMAKE_MATCH_0}")
endif()
