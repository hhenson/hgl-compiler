# What the CMake package of libhglrt (hglrtConfig.cmake) holds hgraph's and
# its dependencies' imported targets to. The package includes this in the
# consumer's project, and again in the project of its own that it tries the
# packages in; `_hglrt_check_packages` is what that project runs. Both set
# the recorded prefixes, `_hglrt_sdk` and `_hglrt_deps`, and the recorded
# versions, `_hglrt_version_<dependency>`, first (hgl-compiler#1805).

set(_hglrt_packages hgraph fmt spdlog simdjson)
set(_hglrt_dependencies fmt spdlog simdjson)
set(_hglrt_prefix_hgraph "${_hglrt_sdk}")
foreach(_hglrt_package IN LISTS _hglrt_dependencies)
    set(_hglrt_prefix_${_hglrt_package} "${_hglrt_deps}")
endforeach()
set(_hglrt_targets_hgraph hgraph::runtime hgraph::wiring)
set(_hglrt_targets_fmt fmt::fmt)
set(_hglrt_targets_spdlog spdlog::spdlog)
set(_hglrt_targets_simdjson simdjson::simdjson)

# Sets `result` to the files, resolved, that the defined target `target` may
# take its library from. CMake takes a target's library for a configuration
# from `IMPORTED_LOCATION_<CONFIG>` of the configuration itself, listed in
# `IMPORTED_CONFIGURATIONS` or not, of one its `MAP_IMPORTED_CONFIG_<CONFIG>`
# names, or of one the target lists, or from `IMPORTED_LOCATION`: every one
# of these, for every configuration this build may take and the usual ones,
# is looked at.
function(_hglrt_imported_libraries target result)
    set(configurations ${CMAKE_CONFIGURATION_TYPES} ${CMAKE_BUILD_TYPE})
    get_property(multi_config GLOBAL PROPERTY GENERATOR_IS_MULTI_CONFIG)
    if(NOT multi_config AND "${CMAKE_BUILD_TYPE}" STREQUAL "")
        list(APPEND configurations NOCONFIG)
    endif()
    string(TOUPPER "${configurations}" configurations)
    get_property(imported TARGET ${target} PROPERTY IMPORTED_CONFIGURATIONS)
    list(APPEND configurations DEBUG RELEASE RELWITHDEBINFO MINSIZEREL NOCONFIG ${imported})
    list(REMOVE_DUPLICATES configurations)
    # A property is tested as a string, never with `if(VALUE)`: a
    # configuration may be named `OFF`, which `if` takes as false.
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
    set(libraries)
    foreach(property IN LISTS properties)
        get_property(location TARGET ${target} PROPERTY ${property})
        if(NOT "${location}" STREQUAL "")
            file(REAL_PATH "${location}" library)
            list(APPEND libraries "${library}")
        endif()
    endforeach()
    list(REMOVE_DUPLICATES libraries)
    set(${result} "${libraries}" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong with the first target of hgraph or of a
# dependency that is defined, by whoever, and may import a library that is
# not the recorded package's, and to nothing where there is none. A library
# must be in the recorded prefix's `lib` and, once what the recorded package
# itself imports is known (`_hglrt_libraries_<target>`), one of those.
function(_hglrt_check_imports result)
    foreach(package IN LISTS _hglrt_packages)
        # Only a library is resolved. The directory is the recorded one as
        # it was: resolving it too would follow a `lib` replaced since by a
        # link to another prefix's.
        set(directory "${_hglrt_prefix_${package}}/lib")
        foreach(target IN LISTS _hglrt_targets_${package})
            if(NOT TARGET ${target})
                continue()
            endif()
            _hglrt_imported_libraries(${target} libraries)
            string(MAKE_C_IDENTIFIER "${target}" id)
            set(wrong "")
            if("${libraries}" STREQUAL "")
                set(wrong "${target} is defined, and imports no library from ${directory}")
            endif()
            foreach(library IN LISTS libraries)
                get_filename_component(found "${library}" DIRECTORY)
                if(NOT found STREQUAL directory)
                    set(wrong "${target} is imported as ${library}, not from ${directory}")
                    break()
                endif()
                if(DEFINED _hglrt_libraries_${id})
                    list(FIND _hglrt_libraries_${id} "${library}" at)
                    if(at EQUAL -1)
                        set(wrong "${target} is imported as ${library}, which is not the library the recorded package \
gives: ${_hglrt_libraries_${id}}")
                        break()
                    endif()
                endif()
            endforeach()
            if(NOT wrong STREQUAL "")
                set(${result} "${wrong}. Find hglrt before any other package that defines it, or find that package \
in the recorded prefix." PARENT_SCOPE)
                return()
            endif()
        endforeach()
    endforeach()
    set(${result} "" PARENT_SCOPE)
endfunction()

# Finds a dependency in its recorded directory and at its recorded version.
# A macro, so that the targets and the variables `find_package` gives are
# its caller's; `result` is what is wrong where it is not found so, or
# nothing.
macro(_hglrt_find_dependency package result)
    set(${result} "")
    set(_hglrt_recorded "${_hglrt_version_${package}}")
    set(_hglrt_version)
    if(NOT _hglrt_recorded STREQUAL "")
        set(_hglrt_version "${_hglrt_recorded}" EXACT)
    endif()
    find_package(${package} ${_hglrt_version} CONFIG QUIET
        PATHS "${_hglrt_deps}/lib/cmake/${package}" NO_DEFAULT_PATH)
    if(NOT ${package}_FOUND OR NOT TARGET ${_hglrt_targets_${package}})
        set(_hglrt_considered "${${package}_CONSIDERED_VERSIONS}")
        if(NOT _hglrt_considered STREQUAL "" AND NOT _hglrt_considered STREQUAL _hglrt_recorded)
            set(${result} "the ${package} package in ${_hglrt_deps}/lib/cmake/${package} is at version \
${_hglrt_considered}, not ${_hglrt_recorded}.")
        else()
            set(${result} "the ${package} package in ${_hglrt_deps}/lib/cmake/${package} does not give \
${_hglrt_targets_${package}} at version ${_hglrt_recorded}.")
        endif()
    endif()
endmacro()

# Takes the packages: finds each dependency whose target is not defined, then
# hgraph's, and checks what is imported. `result` is why they cannot be
# taken, or nothing. The consumer's lookup is this macro, and so is each
# rehearsal of it, so that what is judged is what will be done. Each
# `<package>_DIR` is the recorded one before it is called.
macro(_hglrt_take result)
    set(${result} "")
    foreach(_hglrt_package IN LISTS _hglrt_dependencies)
        if(NOT TARGET ${_hglrt_targets_${_hglrt_package}})
            _hglrt_find_dependency(${_hglrt_package} ${result})
            # What one imported is checked before the next is looked for,
            # which may find it again.
            if("${${result}}" STREQUAL "")
                _hglrt_check_imports(${result})
            endif()
            if(NOT "${${result}}" STREQUAL "")
                break()
            endif()
        endif()
    endforeach()
    if("${${result}}" STREQUAL "")
        # hgraph's package reads simdjson's version, from the target or from
        # this variable. A consumer that found simdjson in a function has
        # neither.
        get_property(_hglrt_kept TARGET simdjson::simdjson PROPERTY _HGRAPH_SIMDJSON_VERSION)
        if("${_hglrt_kept}" STREQUAL "" AND "${simdjson_VERSION}" STREQUAL "")
            set(simdjson_VERSION "${_hglrt_version_simdjson}")
        endif()
        find_package(hgraph CONFIG QUIET PATHS "${_hglrt_sdk}/lib/cmake/hgraph" NO_DEFAULT_PATH)
        if(NOT hgraph_FOUND OR NOT TARGET hgraph::runtime OR NOT TARGET hgraph::wiring)
            set(${result} "the hgraph package in ${_hglrt_sdk}/lib/cmake/hgraph is not found. \
${hgraph_NOT_FOUND_MESSAGE}")
        else()
            _hglrt_check_imports(${result})
        endif()
    endif()
endmacro()

# Run in a project of its own, whose targets, properties and include guards
# end with it: takes the packages there and writes to `_hglrt_result` what is
# wrong (`_hglrt_wrong`, empty where nothing is). `_hglrt_mode` says which of
# two questions is asked.
#
# `recorded`: are the recorded packages as they should be? They are taken
# with nothing of the consumer's: no target, redirect or disabled search. The
# libraries each target imports are written too.
#
# `rehearsal`: will the consumer's own lookup succeed? They are taken with
# what the consumer has: a stand-in for each of its targets
# (`_hglrt_consumer_targets`), its variables that decide a search
# (`_hglrt_consumer_variables`, each as `_hglrt_consumer_<name>`), the version
# kept on its simdjson and its package redirects.
function(_hglrt_check_packages)
    foreach(package IN LISTS _hglrt_packages)
        set(${package}_DIR "${_hglrt_prefix_${package}}/lib/cmake/${package}")
    endforeach()
    if(_hglrt_mode STREQUAL "rehearsal")
        foreach(target IN LISTS _hglrt_consumer_targets)
            string(MAKE_C_IDENTIFIER "${target}" id)
            if(DEFINED _hglrt_libraries_${id})
                list(GET _hglrt_libraries_${id} 0 library)
                add_library(${target} SHARED IMPORTED)
                set_property(TARGET ${target} PROPERTY IMPORTED_LOCATION "${library}")
            else()
                add_library(${target} INTERFACE IMPORTED)
            endif()
        endforeach()
        if(TARGET simdjson::simdjson AND NOT "${_hglrt_consumer_kept}" STREQUAL "")
            set_property(TARGET simdjson::simdjson PROPERTY _HGRAPH_SIMDJSON_VERSION "${_hglrt_consumer_kept}")
        endif()
        foreach(variable IN LISTS _hglrt_consumer_variables)
            set(${variable} "${_hglrt_consumer_${variable}}")
        endforeach()
        set(CMAKE_FIND_PACKAGE_REDIRECTS_DIR "${_hglrt_consumer_redirects}")
    endif()
    _hglrt_take(wrong)
    set(found "set(_hglrt_wrong [====[${wrong}]====])\n")
    if(wrong STREQUAL "" AND _hglrt_mode STREQUAL "recorded")
        foreach(package IN LISTS _hglrt_packages)
            foreach(target IN LISTS _hglrt_targets_${package})
                _hglrt_imported_libraries(${target} libraries)
                string(MAKE_C_IDENTIFIER "${target}" id)
                string(APPEND found "set(_hglrt_libraries_${id} [====[${libraries}]====])\n")
            endforeach()
        endforeach()
    endif()
    file(WRITE "${_hglrt_result}" "${found}")
endfunction()
