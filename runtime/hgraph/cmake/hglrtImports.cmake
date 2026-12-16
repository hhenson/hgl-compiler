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
# The targets whose headers a user of hglrt may compile against, and the
# properties that say where those are.
set(_hglrt_described
    hgraph::options hgraph::runtime hgraph::wiring hgraph::core
    fmt::fmt spdlog::spdlog spdlog::spdlog_header_only simdjson::simdjson)
set(_hglrt_header_properties INTERFACE_INCLUDE_DIRECTORIES INTERFACE_SYSTEM_INCLUDE_DIRECTORIES)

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
    # A property is read into a name of this package's own: an unset one
    # leaves its variable unset, which would read a cache entry of that name.
    get_property(_hglrt_imported TARGET ${target} PROPERTY IMPORTED_CONFIGURATIONS)
    list(APPEND configurations DEBUG RELEASE RELWITHDEBINFO MINSIZEREL NOCONFIG ${_hglrt_imported})
    list(REMOVE_DUPLICATES configurations)
    # A property is tested as a string, never with `if(VALUE)`: a
    # configuration may be named `OFF`, which `if` takes as false.
    foreach(configuration IN LISTS configurations)
        get_property(_hglrt_mapped TARGET ${target} PROPERTY MAP_IMPORTED_CONFIG_${configuration})
        string(TOUPPER "${_hglrt_mapped}" mapped)
        list(APPEND configurations ${mapped})
    endforeach()
    list(REMOVE_DUPLICATES configurations)
    set(properties IMPORTED_LOCATION)
    foreach(configuration IN LISTS configurations)
        list(APPEND properties "IMPORTED_LOCATION_${configuration}")
    endforeach()
    set(libraries "")
    foreach(property IN LISTS properties)
        get_property(_hglrt_location TARGET ${target} PROPERTY ${property})
        if(NOT "${_hglrt_location}" STREQUAL "")
            file(REAL_PATH "${_hglrt_location}" library)
            list(APPEND libraries "${library}")
        endif()
    endforeach()
    list(REMOVE_DUPLICATES libraries)
    set(${result} "${libraries}" PARENT_SCOPE)
endfunction()

# Sets `result` to the directories the defined target `target` gives in its
# `property`, each that is a path resolved: two ways to one directory are the
# same.
function(_hglrt_imported_headers target property result)
    get_property(_hglrt_given TARGET ${target} PROPERTY ${property})
    set(directories "")
    foreach(directory IN LISTS _hglrt_given)
        if(IS_ABSOLUTE "${directory}" AND NOT directory MATCHES "\\$<")
            file(REAL_PATH "${directory}" directory)
        endif()
        list(APPEND directories "${directory}")
    endforeach()
    set(${result} "${directories}" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong with the first defined target that gives
# headers other than the recorded package's, once those are known
# (`_hglrt_headers_<target>_<property>`), and to nothing where there is none.
# A consumer may mark any of them as system headers.
function(_hglrt_check_headers result)
    foreach(target IN LISTS _hglrt_described)
        string(MAKE_C_IDENTIFIER "${target}" id)
        set(recorded "${_hglrt_headers_${id}_INTERFACE_INCLUDE_DIRECTORIES}")
        if(NOT TARGET ${target} OR NOT DEFINED _hglrt_headers_${id}_INTERFACE_INCLUDE_DIRECTORIES)
            continue()
        endif()
        _hglrt_imported_headers(${target} INTERFACE_INCLUDE_DIRECTORIES given)
        set(wrong "")
        if(NOT "${given}" STREQUAL "${recorded}")
            set(wrong "${target} gives headers from [${given}], where the recorded package gives [${recorded}]")
        else()
            _hglrt_imported_headers(${target} INTERFACE_SYSTEM_INCLUDE_DIRECTORIES system)
            set(known ${recorded} ${_hglrt_headers_${id}_INTERFACE_SYSTEM_INCLUDE_DIRECTORIES})
            foreach(directory IN LISTS system)
                list(FIND known "${directory}" at)
                if(at EQUAL -1)
                    set(wrong "${target} gives headers from ${directory}, which the recorded package does not")
                    break()
                endif()
            endforeach()
        endif()
        if(NOT wrong STREQUAL "")
            set(${result} "${wrong}. Find hglrt before any other package that defines it, or find that package \
in the recorded prefix." PARENT_SCOPE)
            return()
        endif()
    endforeach()
    set(${result} "" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong with the first dependency that is defined and
# known to be at another version than the recorded one, and to nothing where
# there is none. A version is known from `<package>_VERSION`, which a config
# file may set to what it likes once its version file has passed, and, of
# simdjson, from what hgraph's package keeps on the target.
function(_hglrt_check_versions result)
    foreach(package IN LISTS _hglrt_dependencies)
        set(target ${_hglrt_targets_${package}})
        set(recorded "${_hglrt_version_${package}}")
        if(NOT TARGET ${target} OR recorded STREQUAL "")
            continue()
        endif()
        set(name ${package}_VERSION)
        set(_hglrt_given "${${name}}")
        if(("${_hglrt_given}" STREQUAL "" OR "${_hglrt_given}" STREQUAL "${recorded}") AND package STREQUAL "simdjson")
            set(name _HGRAPH_SIMDJSON_VERSION)
            get_property(_hglrt_given TARGET ${target} PROPERTY ${name})
        endif()
        if(NOT "${_hglrt_given}" STREQUAL "" AND NOT "${_hglrt_given}" STREQUAL "${recorded}")
            set(${result} "${target} is defined, and ${name} is ${_hglrt_given}, not ${recorded}. Find that package in \
the recorded prefix." PARENT_SCOPE)
            return()
        endif()
    endforeach()
    set(${result} "" PARENT_SCOPE)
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
    _hglrt_check_headers(wrong)
    set(${result} "${wrong}" PARENT_SCOPE)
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
            # What one gave is checked before the next is looked for, which
            # may find it again, and before hgraph's package keeps a version.
            if("${${result}}" STREQUAL "")
                _hglrt_check_versions(${result})
            endif()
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
            _hglrt_check_versions(${result})
            if("${${result}}" STREQUAL "")
                _hglrt_check_imports(${result})
            endif()
        endif()
    endif()
endmacro()

# Run in a project of its own, whose targets, properties and include guards
# end with it: takes the packages there as the consumer's project does, Threads
# first, with `modules` holding its module for Threads, and writes to
# `_hglrt_result` what is wrong (`_hglrt_wrong`, empty where nothing is).
# `_hglrt_mode` says which of two questions is asked.
#
# `recorded`: are the recorded packages as they should be? They are taken
# with nothing of the consumer's but its languages: no target, variable, cache
# entry or redirect. The libraries and the headers each target gives are
# written too.
#
# `rehearsal`: will the consumer's own lookup succeed? They are taken with
# what the consumer has: a stand-in for each of its targets
# (`_hglrt_consumer_targets`), its variables (the script
# `_hglrt_consumer_variables`; its cache entries are here already), the version
# kept on its simdjson and a copy of its package redirects
# (`_hglrt_consumer_redirects`).
function(_hglrt_check_packages modules)
    # Before any variable of the consumer's is set here, `modules` included.
    set(_hglrt_modules "${modules}")
    if(_hglrt_mode STREQUAL "rehearsal")
        foreach(target IN LISTS _hglrt_consumer_targets)
            string(MAKE_C_IDENTIFIER "${target}" id)
            if(DEFINED _hglrt_libraries_${id} AND NOT "${_hglrt_libraries_${id}}" STREQUAL "")
                list(GET _hglrt_libraries_${id} 0 library)
                add_library(${target} SHARED IMPORTED)
                set_property(TARGET ${target} PROPERTY IMPORTED_LOCATION "${library}")
            else()
                add_library(${target} INTERFACE IMPORTED)
            endif()
            foreach(property IN LISTS _hglrt_header_properties)
                set_property(TARGET ${target} PROPERTY ${property} "${_hglrt_consumer_${id}_${property}}")
            endforeach()
        endforeach()
        if(TARGET simdjson::simdjson AND NOT "${_hglrt_consumer_kept}" STREQUAL "")
            set_property(TARGET simdjson::simdjson PROPERTY _HGRAPH_SIMDJSON_VERSION "${_hglrt_consumer_kept}")
        endif()
        include("${_hglrt_consumer_variables}")
        set(CMAKE_FIND_PACKAGE_REDIRECTS_DIR "${_hglrt_consumer_redirects}")
    endif()
    list(PREPEND CMAKE_MODULE_PATH "${_hglrt_modules}")
    find_package(Threads QUIET)
    if(NOT Threads_FOUND OR NOT TARGET Threads::Threads)
        set(wrong "Threads, which hgraph's package asks for, is not found here.")
    else()
        foreach(package IN LISTS _hglrt_packages)
            set(${package}_DIR "${_hglrt_prefix_${package}}/lib/cmake/${package}")
        endforeach()
        _hglrt_take(wrong)
    endif()
    set(found "set(_hglrt_wrong [====[${wrong}]====])\n")
    if(wrong STREQUAL "" AND _hglrt_mode STREQUAL "recorded")
        foreach(target IN LISTS _hglrt_described)
            if(NOT TARGET ${target})
                continue()
            endif()
            string(MAKE_C_IDENTIFIER "${target}" id)
            get_target_property(type ${target} TYPE)
            if(NOT type STREQUAL "INTERFACE_LIBRARY")
                _hglrt_imported_libraries(${target} libraries)
                string(APPEND found "set(_hglrt_libraries_${id} [====[${libraries}]====])\n")
            endif()
            foreach(property IN LISTS _hglrt_header_properties)
                _hglrt_imported_headers(${target} ${property} headers)
                string(APPEND found "set(_hglrt_headers_${id}_${property} [====[${headers}]====])\n")
            endforeach()
        endforeach()
    endif()
    file(WRITE "${_hglrt_result}" "${found}")
endfunction()
