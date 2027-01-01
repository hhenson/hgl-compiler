//! The C++ runtime library the generated code links, `libhglrt`, as
//! this target carries it.
//!
//! The library is this repository's `runtime/hgraph`, a CMake project. The
//! build script puts every file of it into the crate ([`FILES`]), so
//! that the build driver can write them out and build the library once
//! for each SDK, wherever `hgl` is installed. Which of core's operations
//! the library defines is said here ([`provides`]), against the list of
//! `hgl_lower::operations`, so that a call of one it does not
//! is reported, as any other form the target does not write yet. A test
//! holds that to the library's headers, which answer for a native that the
//! list does not know. This
//! is the bundled provider binding used by the hgraph target (NATIVE-4).

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::emit::names::listed;

/// Every file of `runtime/hgraph`, as its path under that directory, with
/// `/` between its parts, and its bytes, in the order of the paths.
/// Empty where `hgl` was built from a tree without the library.
pub static FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/runtime_files.rs"));

/// The header every generated module's unit includes first, under the
/// library's include directory: the fixed include set, which the build
/// driver precompiles.
pub const HEADER: &str = "hglrt/hglrt.h";

/// The extra runtime header for units that define tests (TST-2 to TST-11).
pub const TEST_HEADER: &str = "hglrt/testing.h";

/// The header an entry unit includes, and no other: the test host's
/// registration and `main`, with nothing of hgraph's, so that the build
/// driver compiles an entry unit with no precompiled header, in a
/// fraction of the time a module's unit takes.
pub const HOST_HEADER: &str = "hglrt/host.h";

/// The header an application's entry unit includes, and no other: the
/// host of an application's run (UNIT-14), with nothing of hgraph's, as
/// [`HOST_HEADER`] is for an entry unit of tests.
pub const APPLICATION_HOST_HEADER: &str = "hglrt/application_host.h";

/// The C++ namespace the library defines its names in: core's natives
/// among them.
pub const NAMESPACE: &str = "hglrt";

/// The namespace for test body support in `hglrt/testing.h`, test registration
/// and `main` in `hglrt/host.h`, and the shared run interface used by
/// applications and tests in `hglrt/run.h`.
pub const TESTING: &str = "hglrt::testing";

/// True where `hgl` carries the library's sources.
pub fn available() -> bool {
    !FILES.is_empty()
}

/// The operations of core's list that the library has no function for, by the
/// name `names::operation` gives them, and what writes each in its place. A
/// call that reaches the library's name of one is reported.
#[rustfmt::skip]
const WITHOUT_FUNCTION: &[(&str, &str)] = &[
    // FMT-3, FMT-5: a call is written out for its pattern and its arguments.
    ("format_str_As_Ks_str_str", "formatting"),
    ("fn__format_value", "formatting"),
    ("fn__format", "formatting"),
    // END-9: a read of what left a window is checked where it stands.
    ("fn_removed_value", "windows"),
    // MAP-1, RED-1: a graph's step of its own.
    ("wire_map_fn_____Ps______R_As_Join_set_K__", "mapping"),
    ("wire_map_fn_____Ps______R_As_Join", "mapping"),
    ("wire_map_fn_____Ps___As_Join_set_K__", "mapping"),
    ("wire_map_fn_____Ps___As_Join", "mapping"),
    ("wire_reduce_fn_V__V_____V_list_V__V_", "reduction"),
    ("wire_reduce_fn_V__V_____V_set_V__V_", "reduction"),
    ("wire_reduce_fn_V__V_____V_dict_K__V__V_", "reduction"),
    ("wire_reduce_fn_L__R_____L_list_R__L", "reduction"),
    // TYPE-2 (#5738): ahead of the pinned core, and only hgl-rust has it. A call is reported.
    ("fn_time_after_midnight", "nothing yet"),
];

/// True where the library defines the function `name`, a native of core as
/// `names::provider` names it (NATIVE-7).
///
/// The list answers for each of its operations. A program can hold another
/// core than the pinned one, which declares natives that the list does not
/// know, `lt_` of two `bytes` say: the library's headers answer for those.
pub fn provides(name: &str) -> bool {
    static DECLARED: LazyLock<HashSet<String>> = LazyLock::new(declared);
    if listed(name) {
        available() && WITHOUT_FUNCTION.iter().all(|(without, _)| name != *without)
    } else {
        DECLARED.contains(name)
    }
}

/// Each name under the library's `include/` that is followed by `(`. One that
/// only a comment writes so is taken for a function too, and a call of it
/// would then fail to compile.
fn declared() -> HashSet<String> {
    FILES
        .iter()
        .filter(|(path, _)| path.starts_with("include/"))
        .filter_map(|(_, bytes)| std::str::from_utf8(bytes).ok())
        .flat_map(called_names)
        .collect()
}

/// Core's enums that the library declares in its own namespace, as its
/// natives take them, with core's members in core's order. The generated
/// code names the library's, and writes no enum of its own for one. So
/// the header of each is one that [`HEADER`] includes: any module may name
/// the enum. The library's other enums are its own affair, and are not
/// listed. A test holds the list to the headers and to core's sources.
const ENUMS: &[&str] = &[
    "ByteOrder",
    "ClosedEnds",
    "CmpResult",
    "InvalidPolicy",
    "LogLevel",
    "Rounding",
    "Stream",
    "ZeroPolicy",
    "channel_status",
];

/// True where the library declares core's public enum `name` (TYPE-7). It
/// answers for a declaration that core exports: a program's enum, or one that
/// is private to core or to its tests, is never the library's.
pub fn declares_enum(name: &str) -> bool {
    available() && ENUMS.contains(&name)
}

/// Every name in `text` that a `(` follows, spaces between allowed.
fn called_names(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut names = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let starts = bytes[at].is_ascii_alphabetic() || bytes[at] == b'_';
        let follows = at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
        if !starts || follows {
            at += 1;
            continue;
        }
        let begin = at;
        while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
            at += 1;
        }
        let mut next = at;
        while next < bytes.len() && bytes[next].is_ascii_whitespace() {
            next += 1;
        }
        if bytes.get(next) == Some(&b'(') {
            names.push(text[begin..at].to_string());
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::{ENUMS, FILES, HEADER, WITHOUT_FUNCTION, called_names, declares_enum, provides};
    use crate::emit::names::operation;
    use hgl_lower::operations::OPERATIONS;
    use std::collections::BTreeSet;

    /// The text of the library's header `name`, as `#include` writes it.
    fn header(name: &str) -> Option<&'static str> {
        let path = format!("include/{name}");
        let (_, bytes) = FILES.iter().find(|(file, _)| *file == path)?;
        std::str::from_utf8(bytes).ok()
    }

    /// TYPE-7: the library names each of core's enums that it declares,
    /// `"core::ZeroPolicy"`, and none of its private ones (#5341). Generated
    /// code names the library's in place of core's, and includes [`HEADER`]
    /// alone (#2570). That each stands in the library's own namespace, the C++
    /// compiler checks: the SDK fixture `values/demo.library_enums.hgl` names
    /// them all.
    #[test]
    fn the_listed_enums_are_those_of_core_that_the_common_header_declares() {
        let mut included = BTreeSet::new();
        let mut left = vec![HEADER.to_string()];
        while let Some(name) = left.pop() {
            let Some(text) = header(&name) else { continue };
            if included.insert(name) {
                left.extend(text.lines().filter_map(|line| {
                    let name = line.strip_prefix("#include <")?.split_once('>')?.0;
                    Some(name.to_string())
                }));
            }
        }
        // Of every header, so that one the common header leaves out is found.
        let mut named = BTreeSet::new();
        for (path, _) in FILES {
            let Some(text) = path.strip_prefix("include/").and_then(header) else {
                continue;
            };
            for after in text.split("return {\"core::").skip(1) {
                let name = after.split('"').next().expect("an enum's name");
                // At the start of a line: in no class and no function.
                assert!(
                    text.contains(&format!("\nenum class {name} {{")),
                    "`{path}` names `{name}` and does not declare it"
                );
                assert!(
                    included.contains(&path["include/".len()..]),
                    "`{HEADER}` does not include `{path}`, which declares `{name}`"
                );
                named.insert(name);
            }
        }
        assert_eq!(named.into_iter().collect::<Vec<_>>(), ENUMS);
        for name in ENUMS {
            let declaration = format!("export enum {name} {{");
            assert!(
                hgl_analyser::CORE_FILES
                    .iter()
                    .any(|(_, source)| source.lines().any(|line| line == declaration)),
                "core exports no enum `{name}`"
            );
            assert!(declares_enum(name));
        }
        // Private enums of the library, in a class and in a namespace.
        assert!(!declares_enum("Action") && !declares_enum("Kind"));
    }

    #[test]
    fn a_declared_function_is_found_by_its_name() {
        let header = "std::int64_t add__i64_i64(std::int64_t lhs, std::int64_t rhs);\n\
                      bool eq__i64_i64_f64_f64 (std::int64_t, std::int64_t, double, double);\n\
                      int x = 3; // not_called";
        let found = called_names(header);
        assert!(found.contains(&"add__i64_i64".to_string()));
        assert!(found.contains(&"eq__i64_i64_f64_f64".to_string()));
        assert!(!found.iter().any(|name| name == "not_called" || name == "x"));
    }

    /// NATIVE-4, NATIVE-7: what the target says the library has is what its
    /// headers declare, of every operation of core and of those a later core
    /// declares (`sqrt`, NUM-14).
    #[test]
    fn the_library_declares_each_operation_the_target_says_it_does() {
        let declared = super::declared();
        let names: BTreeSet<_> = OPERATIONS.iter().map(|row| operation(row).0).collect();
        for name in &names {
            assert_eq!(provides(name), declared.contains(name), "{name}");
        }
        for (name, _) in WITHOUT_FUNCTION {
            assert!(names.contains(*name), "no operation is named {name}");
        }
        assert!(provides("sqrt_f64") && provides("fn_log_message"));
        // An older core declares these, which the pinned one writes in HGL.
        for name in ["lt__bytes_bytes", "ge__i64_f64", "getitem__str_i64"] {
            assert!(!names.contains(name) && provides(name), "{name}");
        }
        assert!(!provides("probe_i64"));
    }

    /// EXPR-35: core's `slice` (hgl_core#835) calls these private natives, each named `fn_` and its HGL name by
    /// `names::provider`, and gives them its `ClosedEnds` whole.
    #[test]
    fn the_natives_of_slice_are_provided_by_the_runtime_library() {
        for name in ["fn_slice_str", "fn_slice_bytes", "fn_slice_walk"] {
            assert!(super::provides(name), "`{name}` is not declared");
        }
        assert!(declares_enum("ClosedEnds"));
    }
}
