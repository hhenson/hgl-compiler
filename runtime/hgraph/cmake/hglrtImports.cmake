# What the CMake package of libhglrt (hglrtConfig.cmake) holds hgraph's and
# its dependencies' imported targets to. The library's own configure includes
# this to record what those targets import (`_hglrt_record_imports`), and the
# package includes it in the consumer's project to hold the consumer's to
# that. Both set the recorded prefixes, `_hglrt_sdk` and `_hglrt_deps`, first;
# the package also sets the recorded versions, `_hglrt_version_<dependency>`
# (hgl-compiler#1805).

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

# Sets `result` to `value` as a bracket argument that the value does not end.
# CMake drops the newline that opens one.
function(_hglrt_quoted value result)
    set(_hglrt_fence "====")
    while(TRUE)
        string(FIND "${value}]" "]${_hglrt_fence}]" _hglrt_at)
        if(_hglrt_at EQUAL -1)
            break()
        endif()
        string(APPEND _hglrt_fence "=")
    endwhile()
    set(${result} "[${_hglrt_fence}[\n${value}]${_hglrt_fence}]" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong, in three lines: `headline`, what was
# expected and what there is instead. What to do about it depends on when it
# was found, and is the caller's to add.
function(_hglrt_mismatch result headline expected actual)
    set(${result} "${headline}\n  expected: ${expected}\n  actual:   ${actual}" PARENT_SCOPE)
endfunction()

# Sets `result` to the names a config file of `package` and its version file
# may have. For a config file `X.cmake`, CMake runs `X-version.cmake` where
# that is a file, and otherwise `XVersion.cmake`.
function(_hglrt_package_files package result)
    string(TOLOWER "${package}" lower)
    set(files "")
    foreach(stem "${package}Config" "${lower}-config")
        list(APPEND files "${stem}.cmake" "${stem}-version.cmake" "${stem}Version.cmake")
    endforeach()
    set(${result} "${files}" PARENT_SCOPE)
endfunction()

# Sets `result` to what there is at `path`: no file, a directory or a file,
# and a version file with its hash. A config file's contents are not compared:
# what it imports is, once it has.
function(_hglrt_file_state path result)
    if(IS_DIRECTORY "${path}")
        set(state "a directory")
    elseif(NOT EXISTS "${path}")
        set(state "no such file")
    elseif(NOT path MATCHES "[Vv]ersion\\.cmake$")
        set(state "a file")
    else()
        file(SHA256 "${path}" hash)
        set(state "SHA-256 ${hash}")
    endif()
    set(${result} "${state}" PARENT_SCOPE)
endfunction()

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

# Run where hgraph's package and its dependencies' have been found for the
# library's own build: sets `result` to CMake code that says what each target
# imports there, `_hglrt_libraries_<target>` for the library files, resolved,
# and `_hglrt_headers_<target>_<property>` for the header directories; and what
# files each package is: the config file `find_package` loaded,
# `_hglrt_config_file_<package>`, the version file CMake runs for it,
# `_hglrt_version_file_<package>`, and for a dependency what there was at each
# name either could have, `_hglrt_files_<package>_<name>`. The package is
# configured with that code in it.
function(_hglrt_record_imports result)
    set(code "")
    foreach(package IN LISTS _hglrt_packages)
        set(directory "${_hglrt_prefix_${package}}/lib/cmake/${package}")
        set(name ${package}_CONFIG)
        if("${${name}}" STREQUAL "")
            message(FATAL_ERROR "find_package(${package}) does not say which config file it loaded: ${name} is empty")
        endif()
        get_filename_component(file "${${name}}" NAME)
        set(config "${directory}/${file}")
        string(REGEX REPLACE "\\.cmake$" "" stem "${config}")
        set(version "${stem}-version.cmake")
        if(NOT EXISTS "${version}" OR IS_DIRECTORY "${version}")
            set(version "${stem}Version.cmake")
        endif()
        foreach(file config version)
            if(NOT EXISTS "${${file}}" OR IS_DIRECTORY "${${file}}")
                message(FATAL_ERROR "the ${package} package in ${directory} lacks \
its config file or its version file: ${${file}}")
            endif()
        endforeach()
        _hglrt_quoted("${config}" given)
        string(APPEND code "set(_hglrt_config_file_${package} ${given})\n")
        _hglrt_quoted("${version}" given)
        string(APPEND code "set(_hglrt_version_file_${package} ${given})\n")
        list(FIND _hglrt_dependencies ${package} at)
        if(NOT at EQUAL -1)
            _hglrt_package_files(${package} names)
            foreach(file IN LISTS names)
                _hglrt_file_state("${directory}/${file}" state)
                string(APPEND code "set(_hglrt_files_${package}_${file} \"${state}\")\n")
            endforeach()
        endif()
    endforeach()
    foreach(target IN LISTS _hglrt_described)
        if(NOT TARGET ${target})
            continue()
        endif()
        string(MAKE_C_IDENTIFIER "${target}" id)
        get_target_property(type ${target} TYPE)
        if(NOT type STREQUAL "INTERFACE_LIBRARY")
            _hglrt_imported_libraries(${target} given)
            _hglrt_quoted("${given}" given)
            string(APPEND code "set(_hglrt_libraries_${id} ${given})\n")
        endif()
        foreach(property IN LISTS _hglrt_header_properties)
            _hglrt_imported_headers(${target} ${property} given)
            _hglrt_quoted("${given}" given)
            string(APPEND code "set(_hglrt_headers_${id}_${property} ${given})\n")
        endforeach()
    endforeach()
    set(${result} "${code}" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong with the first defined target that gives
# headers other than the recorded package's, and to nothing where there is
# none. A consumer may mark any of them as system headers.
function(_hglrt_check_headers result)
    foreach(target IN LISTS _hglrt_described)
        string(MAKE_C_IDENTIFIER "${target}" id)
        set(recorded "${_hglrt_headers_${id}_INTERFACE_INCLUDE_DIRECTORIES}")
        if(NOT TARGET ${target} OR NOT DEFINED _hglrt_headers_${id}_INTERFACE_INCLUDE_DIRECTORIES)
            continue()
        endif()
        _hglrt_imported_headers(${target} INTERFACE_INCLUDE_DIRECTORIES given)
        if(NOT "${given}" STREQUAL "${recorded}")
            _hglrt_mismatch(wrong "${target} gives headers from [${given}]"
                "INTERFACE_INCLUDE_DIRECTORIES [${recorded}]" "[${given}]")
            set(${result} "${wrong}" PARENT_SCOPE)
            return()
        endif()
        _hglrt_imported_headers(${target} INTERFACE_SYSTEM_INCLUDE_DIRECTORIES system)
        set(known ${recorded} ${_hglrt_headers_${id}_INTERFACE_SYSTEM_INCLUDE_DIRECTORIES})
        foreach(directory IN LISTS system)
            list(FIND known "${directory}" at)
            if(at EQUAL -1)
                _hglrt_mismatch(wrong "${target} gives headers from ${directory}, which the recorded package does not"
                    "system header directories among [${known}]" "[${system}]")
                set(${result} "${wrong}" PARENT_SCOPE)
                return()
            endif()
        endforeach()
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
            _hglrt_mismatch(wrong "${target} is defined, and ${name} is ${_hglrt_given}, not ${recorded}"
                "${package} ${recorded}" "${package} ${_hglrt_given}")
            set(${result} "${wrong}" PARENT_SCOPE)
            return()
        endif()
    endforeach()
    set(${result} "" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong with the first target of hgraph or of a
# dependency that is defined, by whoever, and may import a library that is
# not the recorded package's, or gives other headers, and to nothing where
# there is none. A library must be in the recorded prefix's `lib` and one of
# those recorded for the target (`_hglrt_libraries_<target>`).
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
            set(recorded "${_hglrt_libraries_${id}}")
            set(wrong "")
            if("${libraries}" STREQUAL "")
                _hglrt_mismatch(wrong "${target} is defined, and imports no library from ${directory}"
                    "${recorded}" "no imported library")
            endif()
            foreach(library IN LISTS libraries)
                get_filename_component(found "${library}" DIRECTORY)
                list(FIND recorded "${library}" at)
                if(NOT found STREQUAL directory)
                    _hglrt_mismatch(wrong "${target} is imported as ${library}, not from ${directory}"
                        "${recorded}" "${library}")
                    break()
                elseif(at EQUAL -1)
                    _hglrt_mismatch(wrong "${target} is imported as ${library}, which is not the library the recorded \
package gives" "${recorded}" "${library}")
                    break()
                endif()
            endforeach()
            if(NOT wrong STREQUAL "")
                set(${result} "${wrong}" PARENT_SCOPE)
                return()
            endif()
        endforeach()
    endforeach()
    _hglrt_check_headers(wrong)
    set(${result} "${wrong}" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong with the recorded package of the dependency
# `package` by its config and version files, or to nothing: each name one
# could have must hold what it held, so CMake chooses and runs what it chose
# and ran. A version file is read and compared, never run. It is a CMake
# script, which may do anything; only `find_package` runs it, once the imports
# have begun, with what CMake gives one.
function(_hglrt_check_version_file package result)
    set(${result} "" PARENT_SCOPE)
    set(directory "${_hglrt_prefix_${package}}/lib/cmake/${package}")
    set(selected "${_hglrt_version_file_${package}}")
    get_filename_component(name "${selected}" NAME)
    set(recorded "${_hglrt_files_${package}_${name}}")
    _hglrt_file_state("${selected}" found)
    if(NOT found STREQUAL recorded)
        _hglrt_mismatch(wrong "the ${package} package in ${directory} has another version file than the one hglrt was \
built against" "${selected} with ${recorded}" "${found}")
        set(${result} "${wrong}" PARENT_SCOPE)
        return()
    endif()
    _hglrt_package_files(${package} names)
    foreach(name IN LISTS names)
        set(recorded "${_hglrt_files_${package}_${name}}")
        _hglrt_file_state("${directory}/${name}" found)
        if(NOT found STREQUAL recorded)
            _hglrt_mismatch(wrong "the ${package} package in ${directory} has other config or version files than hglrt \
was built against: ${name}" "${recorded}" "${found}")
            set(${result} "${wrong}" PARENT_SCOPE)
            return()
        endif()
    endforeach()
endfunction()

# Finds a dependency in its recorded directory and at its recorded version. A
# macro, so that the targets and the variables `find_package` gives are its
# caller's, and a redirect runs in the consumer's scope; `result` is what is
# wrong where it is not found so, or nothing.
macro(_hglrt_find_dependency package result)
    set(${result} "")
    set(_hglrt_version)
    if(NOT "${_hglrt_version_${package}}" STREQUAL "")
        set(_hglrt_version "${_hglrt_version_${package}}" EXACT)
    endif()
    find_package(${package} ${_hglrt_version} CONFIG QUIET
        PATHS "${_hglrt_deps}/lib/cmake/${package}" NO_DEFAULT_PATH)
    if(NOT ${package}_FOUND OR NOT TARGET ${_hglrt_targets_${package}})
        set(_hglrt_target_is "not defined")
        if(TARGET ${_hglrt_targets_${package}})
            set(_hglrt_target_is "defined")
        endif()
        _hglrt_mismatch(${result}
            "the ${package} package in ${_hglrt_deps}/lib/cmake/${package} does not give \
${_hglrt_targets_${package}} at version ${_hglrt_version_${package}}"
            "${package} ${_hglrt_version_${package}} from ${_hglrt_deps}/lib/cmake/${package}, defining \
${_hglrt_targets_${package}}"
            "${package}_FOUND is [${${package}_FOUND}], ${package}_DIR is [${${package}_DIR}], \
${_hglrt_targets_${package}} is ${_hglrt_target_is}, versions considered [${${package}_CONSIDERED_VERSIONS}] \
${${package}_NOT_FOUND_MESSAGE}")
    endif()
endmacro()

# Takes the packages, in the consumer's project and once: finds each
# dependency whose target is not defined, then hgraph's, and checks what is
# imported. `result` is what is wrong, or nothing. Each `<package>_DIR` is the
# recorded one before it is called.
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
            _hglrt_mismatch(${result} "the hgraph package in ${_hglrt_sdk}/lib/cmake/hgraph is not found"
                "hgraph from ${_hglrt_sdk}/lib/cmake/hgraph, defining hgraph::runtime and hgraph::wiring"
                "hgraph_FOUND is [${hgraph_FOUND}], hgraph_DIR is [${hgraph_DIR}] ${hgraph_NOT_FOUND_MESSAGE}")
        else()
            _hglrt_check_versions(${result})
            if("${${result}}" STREQUAL "")
                _hglrt_check_imports(${result})
            endif()
        endif()
    endif()
endmacro()
