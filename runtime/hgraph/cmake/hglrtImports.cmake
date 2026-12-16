# What the CMake package of libhglrt (hglrtConfig.cmake) holds hgraph's and
# its dependencies' imported targets to. The package includes this in the
# consumer's project, and again in the project of its own that it tries the
# packages in; `_hglrt_check_packages` is what that project runs. Both set
# the recorded prefixes, `_hglrt_sdk` and `_hglrt_deps`, and the recorded
# versions, `_hglrt_version_<dependency>`, first (hgl-compiler#1805).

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

# Sets `_hglrt_variable` to whether the name `_hglrt_name` is bound to a
# variable here, beside any cache entry of that name. A name with a cache
# entry is defined with or without a variable; where the two read the same,
# the entry is changed for a moment, and a variable does not change with it.
# A macro: a function has variables of its own, `ARGV` among them.
macro(_hglrt_find_variable)
    set(_hglrt_variable FALSE)
    if(DEFINED ${_hglrt_name})
        set(_hglrt_variable TRUE)
    endif()
    if(_hglrt_variable AND DEFINED CACHE{${_hglrt_name}})
        set(_hglrt_entry "$CACHE{${_hglrt_name}}")
        if("${${_hglrt_name}}" STREQUAL "${_hglrt_entry}")
            set_property(CACHE "${_hglrt_name}" PROPERTY VALUE "${_hglrt_entry}_hglrt")
            if(NOT "${${_hglrt_name}}" STREQUAL "${_hglrt_entry}")
                set(_hglrt_variable FALSE)
            endif()
            set_property(CACHE "${_hglrt_name}" PROPERTY VALUE "${_hglrt_entry}")
        endif()
    endif()
endmacro()

# In the project a lookup is rehearsed in, and only there. The consumer's
# hooks into language and project setup are bound as they are for the
# consumer, for a redirect to read, and are unbound for the length of each
# command that would run them: a rehearsal that is refused is to have run
# none. `check_language` configures a project in a process of its own, and
# hands it the toolchain file on its command line.
if(_hglrt_contain_hooks)
    macro(_hglrt_hide_hooks)
        get_cmake_property(_hglrt_hooks CACHE_VARIABLES)
        get_cmake_property(_hglrt_bound VARIABLES)
        list(APPEND _hglrt_hooks ${_hglrt_bound})
        list(REMOVE_DUPLICATES _hglrt_hooks)
        list(FILTER _hglrt_hooks INCLUDE REGEX
            "^CMAKE_(MODULE_PATH|TOOLCHAIN_FILE|USER_MAKE_RULES_OVERRIDE.*|PROJECT_.*INCLUDE.*)$")
        foreach(_hglrt_name IN LISTS _hglrt_hooks)
            unset(_hglrt_hidden_variable_${_hglrt_name})
            unset(_hglrt_hidden_entry_${_hglrt_name})
            _hglrt_find_variable()
            if(_hglrt_variable)
                set(_hglrt_hidden_variable_${_hglrt_name} "${${_hglrt_name}}")
            endif()
            if(DEFINED CACHE{${_hglrt_name}})
                set(_hglrt_hidden_entry_${_hglrt_name} "$CACHE{${_hglrt_name}}")
                get_property(_hglrt_hidden_type_${_hglrt_name} CACHE "${_hglrt_name}" PROPERTY TYPE)
            endif()
            unset(${_hglrt_name})
            unset(${_hglrt_name} CACHE)
        endforeach()
    endmacro()

    # The entry first: under some policies, writing it unbinds the variable.
    macro(_hglrt_show_hooks)
        foreach(_hglrt_name IN LISTS _hglrt_hooks)
            if(DEFINED _hglrt_hidden_entry_${_hglrt_name})
                if("${_hglrt_hidden_type_${_hglrt_name}}" MATCHES "^(BOOL|FILEPATH|PATH|STRING|INTERNAL|STATIC)$")
                    set(${_hglrt_name} "${_hglrt_hidden_entry_${_hglrt_name}}"
                        CACHE ${_hglrt_hidden_type_${_hglrt_name}} "" FORCE)
                else()
                    set(${_hglrt_name} "${_hglrt_hidden_entry_${_hglrt_name}}" CACHE STRING "" FORCE)
                    set_property(CACHE "${_hglrt_name}" PROPERTY TYPE UNINITIALIZED)
                endif()
            endif()
            if(DEFINED _hglrt_hidden_variable_${_hglrt_name})
                set(${_hglrt_name} "${_hglrt_hidden_variable_${_hglrt_name}}")
            endif()
        endforeach()
    endmacro()

    macro(project)
        _hglrt_hide_hooks()
        _project(${ARGV})
        _hglrt_show_hooks()
    endmacro()

    macro(enable_language)
        _hglrt_hide_hooks()
        _enable_language(${ARGV})
        _hglrt_show_hooks()
    endmacro()

    # Functions, so that the arguments can be passed on as they were given.
    # What each sets for its caller is handed back by name.
    function(try_compile)
        _hglrt_hide_hooks()
        set(_hglrt_call "")
        set(_hglrt_results "")
        set(_hglrt_before "")
        math(EXPR _hglrt_last "${ARGC} - 1")
        foreach(_hglrt_at RANGE ${_hglrt_last})
            set(_hglrt_word "${ARGV${_hglrt_at}}")
            _hglrt_quoted("${_hglrt_word}" _hglrt_argument)
            string(APPEND _hglrt_call " ${_hglrt_argument}")
            if(_hglrt_before MATCHES "^(OUTPUT_VARIABLE|COPY_FILE_ERROR)$" OR _hglrt_word STREQUAL "NO_CACHE")
                list(APPEND _hglrt_results "${_hglrt_word}")
            endif()
            set(_hglrt_before "${_hglrt_word}")
        endforeach()
        cmake_language(EVAL CODE "_try_compile(${_hglrt_call})")
        _hglrt_show_hooks()
        list(FIND _hglrt_results NO_CACHE _hglrt_at)
        if(NOT _hglrt_at EQUAL -1)
            list(APPEND _hglrt_results "${ARGV0}")
        endif()
        foreach(_hglrt_name IN LISTS _hglrt_results)
            if(DEFINED ${_hglrt_name})
                set(${_hglrt_name} "${${_hglrt_name}}" PARENT_SCOPE)
            endif()
        endforeach()
    endfunction()

    function(try_run)
        _hglrt_hide_hooks()
        set(_hglrt_call "")
        set(_hglrt_results "")
        set(_hglrt_before "")
        math(EXPR _hglrt_last "${ARGC} - 1")
        foreach(_hglrt_at RANGE ${_hglrt_last})
            set(_hglrt_word "${ARGV${_hglrt_at}}")
            _hglrt_quoted("${_hglrt_word}" _hglrt_argument)
            string(APPEND _hglrt_call " ${_hglrt_argument}")
            if(_hglrt_before MATCHES "^(OUTPUT_VARIABLE|COPY_FILE_ERROR|COMPILE_OUTPUT_VARIABLE|\
RUN_OUTPUT_VARIABLE|RUN_OUTPUT_STDOUT_VARIABLE|RUN_OUTPUT_STDERR_VARIABLE)$" OR _hglrt_word STREQUAL "NO_CACHE")
                list(APPEND _hglrt_results "${_hglrt_word}")
            endif()
            set(_hglrt_before "${_hglrt_word}")
        endforeach()
        cmake_language(EVAL CODE "_try_run(${_hglrt_call})")
        _hglrt_show_hooks()
        list(FIND _hglrt_results NO_CACHE _hglrt_at)
        if(NOT _hglrt_at EQUAL -1)
            list(APPEND _hglrt_results "${ARGV0}" "${ARGV1}")
        endif()
        foreach(_hglrt_name IN LISTS _hglrt_results)
            if(DEFINED ${_hglrt_name})
                set(${_hglrt_name} "${${_hglrt_name}}" PARENT_SCOPE)
            endif()
        endforeach()
    endfunction()

    function(execute_process)
        set(_hglrt_call "")
        set(_hglrt_results "")
        set(_hglrt_before "")
        math(EXPR _hglrt_last "${ARGC} - 1")
        foreach(_hglrt_at RANGE ${_hglrt_last})
            set(_hglrt_word "${ARGV${_hglrt_at}}")
            if(NOT _hglrt_word MATCHES "^-DCMAKE_TOOLCHAIN_FILE(:[A-Z]+)?=")
                _hglrt_quoted("${_hglrt_word}" _hglrt_argument)
                string(APPEND _hglrt_call " ${_hglrt_argument}")
            endif()
            if(_hglrt_before MATCHES "^(OUTPUT|ERROR|RESULT|RESULTS)_VARIABLE$")
                list(APPEND _hglrt_results "${_hglrt_word}")
            endif()
            set(_hglrt_before "${_hglrt_word}")
        endforeach()
        cmake_language(EVAL CODE "_execute_process(${_hglrt_call})")
        foreach(_hglrt_name IN LISTS _hglrt_results)
            if(DEFINED ${_hglrt_name})
                set(${_hglrt_name} "${${_hglrt_name}}" PARENT_SCOPE)
            endif()
        endforeach()
    endfunction()
endif()

# Gives `CMAKE_MATCH_<n>` and their count the values the consumer had, saved
# as `_hglrt_capture_<n>` before the package matched anything.
macro(_hglrt_restore_captures)
    foreach(_hglrt_capture COUNT 0 1 2 3 4 5 6 7 8 9)
        if(DEFINED _hglrt_capture_${_hglrt_capture})
            set(CMAKE_MATCH_${_hglrt_capture} "${_hglrt_capture_${_hglrt_capture}}")
        else()
            unset(CMAKE_MATCH_${_hglrt_capture})
        endif()
    endforeach()
endmacro()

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
# first, and writes to `_hglrt_result` what is wrong (`_hglrt_wrong`, empty
# where nothing is). `_hglrt_mode` says which of two questions is asked.
#
# `recorded`: are the recorded packages as they should be? They are taken
# with nothing of the consumer's but its languages, and Threads is answered by
# the module in `_hglrt_modules`. The libraries and the headers each target
# gives are written too.
#
# `rehearsal`: will the consumer's own lookup succeed? They are taken with
# what the consumer has: a stand-in for each of its targets
# (`_hglrt_consumer_targets`), the version kept on its simdjson, a copy of its
# package redirects (`_hglrt_consumer_redirects`) and its names, from
# `context.cmake`. The first search for Threads is the consumer's own, and the
# module answers the ones after it, as in the consumer's project.
#
# A macro, and every name it uses is the package's: a package redirect is run
# from here, and reads each name that is bound.
macro(_hglrt_check_packages)
    set(_hglrt_wrong "")
    if(_hglrt_mode STREQUAL "rehearsal")
        foreach(_hglrt_target IN LISTS _hglrt_consumer_targets)
            string(MAKE_C_IDENTIFIER "${_hglrt_target}" _hglrt_id)
            if(DEFINED _hglrt_libraries_${_hglrt_id} AND NOT "${_hglrt_libraries_${_hglrt_id}}" STREQUAL "")
                list(GET _hglrt_libraries_${_hglrt_id} 0 _hglrt_library)
                add_library(${_hglrt_target} SHARED IMPORTED)
                set_property(TARGET ${_hglrt_target} PROPERTY IMPORTED_LOCATION "${_hglrt_library}")
            else()
                add_library(${_hglrt_target} INTERFACE IMPORTED)
            endif()
            foreach(_hglrt_property IN LISTS _hglrt_header_properties)
                set_property(TARGET ${_hglrt_target} PROPERTY ${_hglrt_property}
                    "${_hglrt_consumer_${_hglrt_id}_${_hglrt_property}}")
            endforeach()
        endforeach()
        if(TARGET simdjson::simdjson AND NOT "${_hglrt_consumer_kept}" STREQUAL "")
            set_property(TARGET simdjson::simdjson PROPERTY _HGRAPH_SIMDJSON_VERSION "${_hglrt_consumer_kept}")
        endif()
        include("${_hglrt_try_dir}/context.cmake")
        set(CMAKE_FIND_PACKAGE_REDIRECTS_DIR "${_hglrt_consumer_redirects}")
    else()
        list(PREPEND CMAKE_MODULE_PATH "${_hglrt_modules}")
    endif()
    find_package(Threads QUIET)
    if(NOT Threads_FOUND OR NOT TARGET Threads::Threads)
        set(_hglrt_wrong "Threads, which hgraph's package asks for, is not found here.")
    else()
        list(PREPEND CMAKE_MODULE_PATH "${_hglrt_modules}")
        if(_hglrt_mode STREQUAL "rehearsal")
            _hglrt_restore_captures()
        endif()
        foreach(_hglrt_package IN LISTS _hglrt_packages)
            set(${_hglrt_package}_DIR "${_hglrt_prefix_${_hglrt_package}}/lib/cmake/${_hglrt_package}")
        endforeach()
        _hglrt_take(_hglrt_wrong)
    endif()
    set(_hglrt_found "set(_hglrt_wrong [====[${_hglrt_wrong}]====])\n")
    if(_hglrt_wrong STREQUAL "" AND _hglrt_mode STREQUAL "recorded")
        foreach(_hglrt_target IN LISTS _hglrt_described)
            if(NOT TARGET ${_hglrt_target})
                continue()
            endif()
            string(MAKE_C_IDENTIFIER "${_hglrt_target}" _hglrt_id)
            get_target_property(_hglrt_type ${_hglrt_target} TYPE)
            if(NOT _hglrt_type STREQUAL "INTERFACE_LIBRARY")
                _hglrt_imported_libraries(${_hglrt_target} _hglrt_given)
                string(APPEND _hglrt_found "set(_hglrt_libraries_${_hglrt_id} [====[${_hglrt_given}]====])\n")
            endif()
            foreach(_hglrt_property IN LISTS _hglrt_header_properties)
                _hglrt_imported_headers(${_hglrt_target} ${_hglrt_property} _hglrt_given)
                string(APPEND _hglrt_found
                    "set(_hglrt_headers_${_hglrt_id}_${_hglrt_property} [====[${_hglrt_given}]====])\n")
            endforeach()
        endforeach()
    endif()
    file(WRITE "${_hglrt_result}" "${_hglrt_found}")
endmacro()
