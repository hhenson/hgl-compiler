# How the library's configure, its link and its CMake package resolve a path
# that they hold to the recorded SDK and dependencies (hgl-compiler#1805).

# Sets `result` to the file or directory `path` leads to, as the system follows
# it: each link where it is met, and `..` from where the path has led by then.
# `file(REAL_PATH)` removes `..` first unless policy CMP0152 is NEW, which
# CMake before 3.28 does not have, so `lib/link/../x` would read as `lib/x`
# wherever `link` leads. Where nothing is there, `result` is `path` as given:
# that is for the caller to refuse, and resolving it is an error to CMake.
# A path or a link's target is absolute from a leading `/` alone:
# `IS_ABSOLUTE` takes a leading `~` too, which here is part of a name (#1847).
function(_hglrt_real_path path result)
    set(${result} "${path}" PARENT_SCOPE)
    set(rest "${path}")
    # Anchored before it is looked for: `EXISTS` would take a relative path
    # from the directory CMake was launched in.
    if(CMAKE_HOST_UNIX AND NOT rest STREQUAL "" AND NOT rest MATCHES "^/")
        set(rest "${CMAKE_CURRENT_SOURCE_DIR}/${rest}")
    endif()
    if(NOT EXISTS "${rest}")
        return()
    endif()
    if(NOT CMAKE_HOST_UNIX)
        file(REAL_PATH "${path}" resolved)
        set(${result} "${resolved}" PARENT_SCOPE)
        return()
    endif()
    # Taken a name at a time, as text: a name may hold a semicolon, which
    # would split a list. `resolved` holds no link, and is empty for the root.
    set(resolved "")
    set(links 0)
    while(NOT rest STREQUAL "")
        string(FIND "${rest}" "/" slash)
        if(slash EQUAL -1)
            set(name "${rest}")
            set(rest "")
        else()
            string(SUBSTRING "${rest}" 0 ${slash} name)
            math(EXPR after "${slash} + 1")
            string(SUBSTRING "${rest}" ${after} -1 rest)
        endif()
        if(name STREQUAL "" OR name STREQUAL ".")
            continue()
        elseif(name STREQUAL "..")
            string(FIND "${resolved}" "/" slash REVERSE)
            if(NOT slash EQUAL -1)
                string(SUBSTRING "${resolved}" 0 ${slash} resolved)
            endif()
        elseif(IS_SYMLINK "${resolved}/${name}")
            math(EXPR links "${links} + 1")
            if(links GREATER 64)
                return()
            endif()
            file(READ_SYMLINK "${resolved}/${name}" target)
            if(target MATCHES "^/")
                set(resolved "")
            endif()
            set(rest "${target}/${rest}")
        else()
            string(APPEND resolved "/${name}")
        endif()
    endwhile()
    if(resolved STREQUAL "")
        set(resolved "/")
    endif()
    set(${result} "${resolved}" PARENT_SCOPE)
endfunction()
