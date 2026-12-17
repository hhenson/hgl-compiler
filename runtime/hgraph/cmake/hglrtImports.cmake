# What the CMake package of libhglrt (hglrtConfig.cmake) holds hgraph's and
# its dependencies' imported targets to. The library's own configure includes
# this to record what those targets import (`_hglrt_record_imports`), and the
# package includes it in the consumer's project to hold the consumer's to
# that. Both set the recorded prefixes, `_hglrt_sdk` and `_hglrt_deps`, first;
# the package also sets the recorded versions, `_hglrt_version_<dependency>`
# (hgl-compiler#1805).

include("${CMAKE_CURRENT_LIST_DIR}/hglrtPaths.cmake")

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

# Sets `result` to what there is at `path`: no file, a directory or a file,
# with its hash where `hashed`, and where it is a link, what it leads to.
function(_hglrt_file_state path hashed result)
    if(IS_DIRECTORY "${path}")
        set(state "a directory")
    elseif(NOT EXISTS "${path}")
        set(state "no such file")
    else()
        set(state "")
        if(hashed)
            file(SHA256 "${path}" hash)
            set(state "SHA-256 ${hash}")
        endif()
        if(IS_SYMLINK "${path}")
            _hglrt_real_path("${path}" resolved)
            if(NOT state STREQUAL "")
                string(APPEND state ", ")
            endif()
            string(APPEND state "a link to ${resolved}")
        elseif(state STREQUAL "")
            set(state "a file")
        endif()
    endif()
    set(${result} "${state}" PARENT_SCOPE)
endfunction()

# Adds what there is at `path` to the record of `package`'s files: `code`,
# which holds `count` of them so far.
function(_hglrt_record_file package path hashed)
    _hglrt_file_state("${path}" ${hashed} state)
    _hglrt_quoted("${path}" given)
    string(APPEND code "set(_hglrt_path_${package}_${count} ${given})\n")
    string(APPEND code "set(_hglrt_hashed_${package}_${count} ${hashed})\n")
    _hglrt_quoted("${state}" given)
    string(APPEND code "set(_hglrt_state_${package}_${count} ${given})\n")
    math(EXPR count "${count} + 1")
    set(code "${code}" PARENT_SCOPE)
    set(count ${count} PARENT_SCOPE)
endfunction()

# Sets `result` to CMake code that says what there is wherever CMake may take
# a config file of `package` or that file's version file from. For a config
# file `X.cmake`, CMake runs `X-version.cmake` where that is a file, and
# otherwise `XVersion.cmake`. Where `X.cmake` is a link and
# `CMAKE_FIND_PACKAGE_RESOLVE_SYMLINKS` is on, `X` is, from some versions of
# CMake, the file it leads to. The setting and the CMake are the consumer's,
# so both are recorded: every name, what each link leads to, and, of a
# dependency, each version file's hash.
function(_hglrt_record_files package result)
    set(directory "${_hglrt_prefix_${package}}/lib/cmake/${package}")
    set(hashed FALSE)
    list(FIND _hglrt_dependencies ${package} at)
    if(NOT at EQUAL -1)
        set(hashed TRUE)
    endif()
    string(TOLOWER "${package}" lower)
    set(code "")
    set(count 0)
    set(configs 0)
    foreach(stem "${package}Config" "${lower}-config")
        set(config "${directory}/${stem}.cmake")
        _hglrt_record_file(${package} "${config}" FALSE)
        foreach(suffix "-version.cmake" "Version.cmake")
            _hglrt_record_file(${package} "${directory}/${stem}${suffix}" ${hashed})
        endforeach()
        if(EXISTS "${config}" AND NOT IS_DIRECTORY "${config}")
            math(EXPR configs "${configs} + 1")
            _hglrt_real_path("${config}" resolved)
            if(NOT resolved STREQUAL config)
                string(REGEX REPLACE "\\.[^./]*$" "" base "${resolved}")
                foreach(suffix "-version.cmake" "Version.cmake")
                    _hglrt_record_file(${package} "${base}${suffix}" ${hashed})
                endforeach()
            endif()
        endif()
    endforeach()
    if(configs EQUAL 0)
        message(FATAL_ERROR "the ${package} package in ${directory} has no config file")
    endif()
    string(APPEND code "set(_hglrt_count_${package} ${count})\n")
    set(${result} "${code}" PARENT_SCOPE)
endfunction()

# Sets `result` to the paths, as spelled, that the defined target `target` may
# take its library from. CMake takes a target's library for a configuration
# from `IMPORTED_LOCATION_<CONFIG>` of the configuration itself, listed in
# `IMPORTED_CONFIGURATIONS` or not, of one its `MAP_IMPORTED_CONFIG_<CONFIG>`
# names, or of one the target lists, or from `IMPORTED_LOCATION`: every one
# of these, for every configuration this build may take and the usual ones,
# is looked at.
function(_hglrt_imported_locations target result)
    set(configurations ${CMAKE_CONFIGURATION_TYPES} ${CMAKE_BUILD_TYPE})
    get_property(multi_config GLOBAL PROPERTY GENERATOR_IS_MULTI_CONFIG)
    if(NOT multi_config AND "${CMAKE_BUILD_TYPE}" STREQUAL "")
        list(APPEND configurations NOCONFIG)
    endif()
    string(TOUPPER "${configurations}" configurations)
    # A property is read into a name of this package's own: an unset one
    # leaves its variable unset, which would read a cache entry of that name.
    get_property(_hglrt_imported TARGET ${target} PROPERTY IMPORTED_CONFIGURATIONS)
    # However the list spells one, CMake reads its properties in upper case.
    string(TOUPPER "${_hglrt_imported}" imported)
    list(APPEND configurations DEBUG RELEASE RELWITHDEBINFO MINSIZEREL NOCONFIG ${imported})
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
    set(locations "")
    foreach(property IN LISTS properties)
        get_property(_hglrt_location TARGET ${target} PROPERTY ${property})
        if(NOT "${_hglrt_location}" STREQUAL "")
            list(APPEND locations "${_hglrt_location}")
        endif()
    endforeach()
    list(REMOVE_DUPLICATES locations)
    set(${result} "${locations}" PARENT_SCOPE)
endfunction()

# Sets `result` to the files those paths lead to.
function(_hglrt_imported_libraries target result)
    _hglrt_imported_locations(${target} locations)
    set(libraries "")
    foreach(location IN LISTS locations)
        _hglrt_real_path("${location}" library)
        list(APPEND libraries "${library}")
    endforeach()
    list(REMOVE_DUPLICATES libraries)
    set(${result} "${libraries}" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong where the defined target `target` has no
# library for a configuration being built, and to nothing where it has one for
# each. CMake takes the first of what `MAP_IMPORTED_CONFIG_<CONFIG>` names that
# has a location, and nothing else where that is set; without it, the
# configuration's own location, the one for none, or one the target lists.
function(_hglrt_check_configurations target result)
    set(${result} "" PARENT_SCOPE)
    get_property(type TARGET ${target} PROPERTY TYPE)
    if(type STREQUAL "INTERFACE_LIBRARY")
        return()
    endif()
    get_property(multi_config GLOBAL PROPERTY GENERATOR_IS_MULTI_CONFIG)
    if(multi_config)
        set(active ${CMAKE_CONFIGURATION_TYPES})
    elseif("${CMAKE_BUILD_TYPE}" STREQUAL "")
        set(active NOCONFIG)
    else()
        set(active "${CMAKE_BUILD_TYPE}")
    endif()
    foreach(configuration IN LISTS active)
        string(TOUPPER "${configuration}" upper)
        get_property(mapped TARGET ${target} PROPERTY MAP_IMPORTED_CONFIG_${upper} SET)
        if(mapped)
            get_property(_hglrt_candidates TARGET ${target} PROPERTY MAP_IMPORTED_CONFIG_${upper})
            string(TOUPPER "${_hglrt_candidates}" candidates)
            set(by "MAP_IMPORTED_CONFIG_${upper} [${_hglrt_candidates}]")
        else()
            get_property(_hglrt_listed TARGET ${target} PROPERTY IMPORTED_CONFIGURATIONS)
            string(TOUPPER "${_hglrt_listed}" candidates)
            list(PREPEND candidates "${upper}")
            get_property(_hglrt_location TARGET ${target} PROPERTY IMPORTED_LOCATION)
            if(NOT "${_hglrt_location}" STREQUAL "")
                continue()
            endif()
            set(by "IMPORTED_CONFIGURATIONS [${_hglrt_listed}]")
        endif()
        # A map that is empty, or has an empty name in it, names the location
        # for no configuration.
        set(usable FALSE)
        if("${candidates}" STREQUAL "")
            get_property(_hglrt_location TARGET ${target} PROPERTY IMPORTED_LOCATION)
            if(NOT "${_hglrt_location}" STREQUAL "")
                set(usable TRUE)
            endif()
        endif()
        foreach(candidate IN LISTS candidates)
            set(property IMPORTED_LOCATION)
            if(NOT "${candidate}" STREQUAL "")
                set(property "IMPORTED_LOCATION_${candidate}")
            endif()
            get_property(_hglrt_location TARGET ${target} PROPERTY ${property})
            if(NOT "${_hglrt_location}" STREQUAL "")
                set(usable TRUE)
                break()
            endif()
        endforeach()
        if(NOT usable)
            _hglrt_mismatch(wrong "${target} has no library for the configuration ${configuration}"
                "an imported location for ${configuration}" "none, by ${by}")
            set(${result} "${wrong}" PARENT_SCOPE)
            return()
        endif()
    endforeach()
endfunction()

# Sets `result` to the directories the defined target `target` gives in its
# `property`, each that is a path resolved: two ways to one directory are the
# same.
function(_hglrt_imported_headers target property result)
    get_property(_hglrt_given TARGET ${target} PROPERTY ${property})
    set(directories "")
    foreach(directory IN LISTS _hglrt_given)
        if(IS_ABSOLUTE "${directory}" AND NOT directory MATCHES "\\$<")
            _hglrt_real_path("${directory}" directory)
        endif()
        list(APPEND directories "${directory}")
    endforeach()
    set(${result} "${directories}" PARENT_SCOPE)
endfunction()

# Makes `into` hold what `directory` holds, each entry a link to it: a version
# file run from there finds what is beside it.
function(_hglrt_link_entries directory into)
    file(MAKE_DIRECTORY "${into}")
    string(REGEX REPLACE "([][*?])" "[\\1]" pattern "${directory}")
    file(GLOB names LIST_DIRECTORIES TRUE RELATIVE "${directory}" "${pattern}/*")
    foreach(name IN LISTS names)
        file(CREATE_LINK "${directory}/${name}" "${into}/${name}" SYMBOLIC)
    endforeach()
endfunction()

# Makes `mirror` the package directory of `package` with its config files
# empty, and a config file that is a link a link still, to an empty file with
# the same version files beside it. CMake asked for the package there chooses
# and runs the version file it would in `directory`, and loads nothing.
function(_hglrt_mirror_package package directory mirror)
    file(REMOVE_RECURSE "${mirror}")
    _hglrt_link_entries("${directory}" "${mirror}")
    string(TOLOWER "${package}" lower)
    foreach(name "${package}Config.cmake" "${lower}-config.cmake")
        set(config "${directory}/${name}")
        if(NOT EXISTS "${config}" OR IS_DIRECTORY "${config}")
            continue()
        endif()
        set(empty "${mirror}/${name}")
        if(IS_SYMLINK "${config}")
            _hglrt_real_path("${config}" resolved)
            get_filename_component(beside "${resolved}" DIRECTORY)
            get_filename_component(target "${resolved}" NAME)
            set(empty "${mirror}/${target}")
            if(NOT beside STREQUAL directory)
                _hglrt_link_entries("${beside}" "${mirror}/.linked/${name}")
                set(empty "${mirror}/.linked/${name}/${target}")
            endif()
            file(REMOVE "${mirror}/${name}")
            file(CREATE_LINK "${empty}" "${mirror}/${name}" SYMBOLIC)
        endif()
        # Removed first: writing to the link that is there would write to the
        # installed file.
        file(REMOVE "${empty}")
        file(WRITE "${empty}" "")
    endforeach()
endfunction()

# Sets `result` to `path` with its directory resolved and its name as it is:
# one spelling for a file, a link not followed.
function(_hglrt_in_place path result)
    get_filename_component(directory "${path}" DIRECTORY)
    get_filename_component(name "${path}" NAME)
    _hglrt_real_path("${directory}" directory)
    set(${result} "${directory}/${name}" PARENT_SCOPE)
endfunction()

# Sets `result` to the config file of the package in `directory` that `chosen`,
# a config file in its mirror `mirror`, stands for.
function(_hglrt_mirrored directory mirror chosen result)
    _hglrt_in_place("${chosen}" chosen)
    _hglrt_real_path("${mirror}" mirror)
    file(RELATIVE_PATH name "${mirror}" "${chosen}")
    if(name MATCHES "^\\.linked/([^/]+)/")
        _hglrt_real_path("${directory}/${CMAKE_MATCH_1}" config)
    else()
        set(config "${directory}/${name}")
    endif()
    set(${result} "${config}" PARENT_SCOPE)
endfunction()

# Stops the library's configure unless CMake takes the installed package of
# `package` for exactly the version it was found at, as a consumer's lookup
# will ask it to, by the config file that was loaded here: asked for no
# version, CMake may load one config file, and asked for one, another. That
# takes a version file for the config file, and which file that is, of a
# config file that is a link, is for this CMake to say: so it is asked. It is asked in a CMake of its own, of a mirror with empty
# config files: a config file may say a version with no version file there or
# write a redirect that answers in its place, and loading one again may
# change the targets it gave.
function(_hglrt_require_version_file package)
    set(directory "${_hglrt_prefix_${package}}/lib/cmake/${package}")
    set(name ${package}_VERSION)
    set(version "${${name}}")
    set(said "it was found at no version")
    set(status 1)
    set(name ${package}_CONFIG)
    set(loaded "${${name}}")
    if(NOT "${version}" STREQUAL "")
        set(mirror "${CMAKE_CURRENT_BINARY_DIR}/CMakeFiles/hglrt-version-files/${package}")
        _hglrt_mirror_package(${package} "${directory}" "${mirror}")
        file(WRITE "${mirror}.cmake" [=[
cmake_minimum_required(VERSION 3.25)
set(${PACKAGE}_DIR "${DIRECTORY}")
find_package(${PACKAGE} ${VERSION} EXACT CONFIG QUIET PATHS "${DIRECTORY}" NO_DEFAULT_PATH)
if(NOT ${PACKAGE}_FOUND)
    message(FATAL_ERROR "config files [${${PACKAGE}_CONSIDERED_CONFIGS}], versions [${${PACKAGE}_CONSIDERED_VERSIONS}]")
endif()
file(WRITE "${CHOSEN}" "${${PACKAGE}_CONFIG}")
]=])
        execute_process(
            COMMAND "${CMAKE_COMMAND}" "-DPACKAGE=${package}" "-DVERSION=${version}" "-DDIRECTORY=${mirror}"
                "-DCMAKE_SIZEOF_VOID_P=${CMAKE_SIZEOF_VOID_P}"
                "-DCMAKE_FIND_PACKAGE_RESOLVE_SYMLINKS=${CMAKE_FIND_PACKAGE_RESOLVE_SYMLINKS}"
                "-DCHOSEN=${mirror}.chosen"
                -P "${mirror}.cmake"
            RESULT_VARIABLE status
            OUTPUT_VARIABLE said
            ERROR_VARIABLE said)
        if(status STREQUAL "0")
            file(READ "${mirror}.chosen" chosen)
            _hglrt_mirrored("${directory}" "${mirror}" "${chosen}" chosen)
            set(taken "")
            if(NOT loaded STREQUAL "")
                _hglrt_in_place("${loaded}" taken)
            endif()
            if(NOT chosen STREQUAL taken)
                set(status 1)
                set(said "asked for that version CMake takes ${chosen}, and the config file loaded here is [${loaded}]")
            endif()
        endif()
    endif()
    if(NOT status STREQUAL "0")
        message(FATAL_ERROR "the ${package} package in ${directory} has no version file that CMake takes for its \
config file, at the version it was found at\n  expected: a version file that accepts ${package} [${version}] as exactly \
that\n  actual:   ${said}\n  remedy:   install ${package} with its version file.")
    endif()
endfunction()

# Sets `result` to CMake code that keeps `paths`, those of one `kind` that the
# target `id` gives, as they are spelled and with what each leads to.
function(_hglrt_record_paths id kind paths result)
    _hglrt_quoted("${paths}" given)
    set(code "set(_hglrt_spelled_${id}_${kind} ${given})\n")
    set(leads "")
    foreach(path IN LISTS paths)
        _hglrt_real_path("${path}" resolved)
        list(APPEND leads "${resolved}")
    endforeach()
    _hglrt_quoted("${leads}" given)
    string(APPEND code "set(_hglrt_leads_${id}_${kind} ${given})\n")
    set(${result} "${code}" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong with the first recorded path, of a library or
# of a directory of headers, that is gone or leads elsewhere than it did, and
# to nothing where there is none. A path is looked at as the recorded target
# spelled it: what it led to may still be there when the path is not.
function(_hglrt_check_paths result)
    set(${result} "" PARENT_SCOPE)
    foreach(target IN LISTS _hglrt_described)
        string(MAKE_C_IDENTIFIER "${target}" id)
        set(kinds library ${_hglrt_header_properties})
        foreach(kind IN LISTS kinds)
            set(what "the library of ${target}")
            set(thing file)
            if(NOT kind STREQUAL "library")
                set(what "a header directory of ${target}")
                set(thing directory)
            endif()
            set(at 0)
            foreach(path IN LISTS _hglrt_spelled_${id}_${kind})
                list(GET _hglrt_leads_${id}_${kind} ${at} recorded)
                math(EXPR at "${at} + 1")
                set(found "")
                if(NOT EXISTS "${path}")
                    set(found "no such ${thing}")
                elseif(thing STREQUAL "file" AND IS_DIRECTORY "${path}")
                    set(found "a directory")
                elseif(thing STREQUAL "directory" AND NOT IS_DIRECTORY "${path}")
                    set(found "a file")
                endif()
                if(NOT found STREQUAL "")
                    _hglrt_mismatch(wrong "${path}, ${what}, is not there" "the ${thing} ${path}" "${found}")
                    set(${result} "${wrong}" PARENT_SCOPE)
                    return()
                endif()
                _hglrt_real_path("${path}" resolved)
                if(NOT resolved STREQUAL recorded)
                    _hglrt_mismatch(wrong "${path}, ${what}, now resolves to ${resolved}" "${recorded}" "${resolved}")
                    set(${result} "${wrong}" PARENT_SCOPE)
                    return()
                endif()
            endforeach()
        endforeach()
    endforeach()
endfunction()

# Run where hgraph's package and its dependencies' have been found for the
# library's own build: sets `result` to CMake code that says what each target
# imports there, `_hglrt_libraries_<target>` for the library files, resolved,
# and `_hglrt_headers_<target>_<property>` for the header directories, with
# each path as the target spells it and what it led to, for looking at before
# anything is imported (`_hglrt_check_paths`); and each
# package's config and version files (`_hglrt_record_files`). The package is
# configured with that code in it. Each package must have a version file
# (`_hglrt_require_version_file`).
function(_hglrt_record_imports result)
    set(code "")
    foreach(package IN LISTS _hglrt_packages)
        _hglrt_record_files(${package} files)
        string(APPEND code "${files}")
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
            _hglrt_imported_locations(${target} spelled)
            _hglrt_record_paths(${id} library "${spelled}" paths)
            string(APPEND code "${paths}")
        endif()
        foreach(property IN LISTS _hglrt_header_properties)
            get_property(_hglrt_spelled TARGET ${target} PROPERTY ${property})
            set(spelled "")
            foreach(directory IN LISTS _hglrt_spelled)
                if(IS_ABSOLUTE "${directory}" AND NOT directory MATCHES "\\$<" AND IS_DIRECTORY "${directory}")
                    list(APPEND spelled "${directory}")
                endif()
            endforeach()
            _hglrt_record_paths(${id} ${property} "${spelled}" paths)
            string(APPEND code "${paths}")
            _hglrt_imported_headers(${target} ${property} given)
            _hglrt_quoted("${given}" given)
            string(APPEND code "set(_hglrt_headers_${id}_${property} ${given})\n")
        endforeach()
    endforeach()
    foreach(package IN LISTS _hglrt_packages)
        _hglrt_require_version_file(${package})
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
            if(wrong STREQUAL "")
                _hglrt_check_configurations(${target} wrong)
            endif()
            if(NOT wrong STREQUAL "")
                set(${result} "${wrong}" PARENT_SCOPE)
                return()
            endif()
        endforeach()
    endforeach()
    _hglrt_check_headers(wrong)
    set(${result} "${wrong}" PARENT_SCOPE)
endfunction()

# Sets `result` to what is wrong with the config and version files of the
# recorded package of `package`, or to nothing: each place recorded must hold
# what it held, so CMake chooses and runs what it could when hglrt was
# configured. A version file is read and compared, never run. It is a CMake
# script, which may do anything; only `find_package` runs it, once the imports
# have begun, with what CMake gives one. A config file's contents are not
# compared: what it imports is, once it has.
function(_hglrt_check_files package result)
    set(${result} "" PARENT_SCOPE)
    set(directory "${_hglrt_prefix_${package}}/lib/cmake/${package}")
    math(EXPR last "${_hglrt_count_${package}} - 1")
    foreach(at RANGE ${last})
        set(path "${_hglrt_path_${package}_${at}}")
        set(recorded "${_hglrt_state_${package}_${at}}")
        _hglrt_file_state("${path}" ${_hglrt_hashed_${package}_${at}} found)
        if(found STREQUAL recorded)
            continue()
        endif()
        if(recorded MATCHES "^SHA-256 " AND found MATCHES "^SHA-256 ")
            _hglrt_mismatch(wrong "the ${package} package in ${directory} has another version file than the one hglrt \
was built against" "${path} with ${recorded}" "${found}")
        elseif(NOT recorded STREQUAL "no such file" AND (found STREQUAL "no such file" OR found STREQUAL "a directory"))
            _hglrt_mismatch(wrong "the ${package} package in ${directory} lacks its config file or its version file"
                "the file ${path}" "${found}")
        else()
            _hglrt_mismatch(wrong "the ${package} package in ${directory} has other config or version files than hglrt \
was built against: ${path}" "${recorded}" "${found}")
        endif()
        set(${result} "${wrong}" PARENT_SCOPE)
        return()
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
