//! The C++ runtime library the generated code links, `libhglrt`, as
//! this target carries it.
//!
//! The library is this repository's `runtime/hgraph`, a CMake project. The
//! build script puts every file of it into the crate ([`FILES`]), so
//! that the build driver can write them out and build the library once
//! for each SDK, wherever `hgl` is installed. The emitter reads the
//! library's headers for one thing: which of core's native functions
//! the library defines ([`provides`]), so that a call of one it does not
//! is reported, as any other form the target does not write yet. This
//! is the bundled provider binding used by the hgraph target (NATIVE-4).

use std::collections::HashSet;
use std::sync::LazyLock;

/// Every file of `runtime/hgraph`, as its path under that directory, with
/// `/` between its parts, and its bytes, in the order of the paths.
/// Empty where `hgl` was built from a tree without the library.
pub static FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/runtime_files.rs"));

/// The header every generated module's unit includes first, under the
/// library's include directory: the fixed include set, which the build
/// driver precompiles.
pub const HEADER: &str = "hglrt/hglrt.h";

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

/// The namespace of the library's test host (`hglrt/testing.h`): a
/// test's `check` and `statement`, each test's `Registration`, and the
/// `main` of an executable of tests.
pub const TESTING: &str = "hglrt::testing";

/// True where `hgl` carries the library's sources.
pub fn available() -> bool {
    !FILES.is_empty()
}

/// True where the library defines the function `name`: core's native
/// functions are named as `names::native` says (NATIVE-7).
///
/// What it defines is read from its headers, the files under
/// `include/`: each name that is followed by `(`. A name the library
/// declares is so; one that only a comment writes with a `(` after it
/// would be taken for one too, and its call would then fail to compile.
pub fn provides(name: &str) -> bool {
    // `LazyLock` works its value out the first time it is read, and
    // keeps it for every read after.
    static DECLARED: LazyLock<HashSet<String>> = LazyLock::new(|| {
        FILES
            .iter()
            .filter(|(path, _)| path.starts_with("include/"))
            .filter_map(|(_, bytes)| std::str::from_utf8(bytes).ok())
            .flat_map(called_names)
            .collect()
    });
    DECLARED.contains(name)
}

/// True where the library declares the enum `name`, `enum class name`,
/// in its own namespace: one of core's enums its natives take, which
/// has core's members in core's order (`ZeroPolicy`, `Rounding`). The
/// generated code names that one, and writes no enum of its own for it. So
/// its header is one that [`HEADER`] includes: any module may name the enum.
pub fn declares_enum(name: &str) -> bool {
    static DECLARED: LazyLock<HashSet<String>> = LazyLock::new(|| {
        FILES
            .iter()
            .filter(|(path, _)| path.starts_with("include/"))
            .filter_map(|(_, bytes)| std::str::from_utf8(bytes).ok())
            .flat_map(|text| {
                text.split("enum class ")
                    .skip(1)
                    .filter_map(|after| {
                        let name: String = after
                            .chars()
                            .take_while(|character| {
                                character.is_ascii_alphanumeric() || *character == '_'
                            })
                            .collect();
                        (!name.is_empty()).then_some(name)
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    });
    DECLARED.contains(name)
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
    use super::{FILES, HEADER, called_names, declares_enum};
    use std::collections::BTreeSet;

    /// The text of the library's header `name`, as `#include` writes it.
    fn header(name: &str) -> Option<&'static str> {
        let path = format!("include/{name}");
        let (_, bytes) = FILES.iter().find(|(file, _)| *file == path)?;
        std::str::from_utf8(bytes).ok()
    }

    /// Generated code names the library's enum in place of core's, and
    /// includes [`HEADER`] alone (#2570).
    #[test]
    fn the_common_header_declares_each_of_cores_enums_that_the_library_has() {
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
        let core = concat!(env!("CARGO_MANIFEST_DIR"), "/../../spec/hgl_core/hgl/core");
        let mut checked = Vec::new();
        for file in std::fs::read_dir(core).expect("core's sources are read") {
            let source = std::fs::read_to_string(file.expect("an entry").path()).expect("a source");
            for after in source.split("export enum ").skip(1) {
                let name = after.split_whitespace().next().expect("an enum's name");
                if declares_enum(name) {
                    let declaration = format!("enum class {name} ");
                    assert!(
                        included
                            .iter()
                            .filter_map(|file| header(file))
                            .any(|text| text.contains(&declaration)),
                        "`{HEADER}` does not include the header that declares `{name}`"
                    );
                    checked.push(name.to_string());
                }
            }
        }
        assert!(
            checked.iter().any(|name| name == "channel_status"),
            "{checked:?}"
        );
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

    /// NUM-14: `sqrt_f64` is declared in `scalar.h` and discovered by `provides`.
    #[test]
    fn sqrt_f64_is_provided_by_the_runtime_library() {
        assert!(super::provides("sqrt_f64"));
    }

    /// EXPR-35: core's `slice` (hgl_core#835) calls these private natives, each named `fn_` and its HGL name by
    /// `names::native_function`, and gives them its `ClosedEnds` whole.
    #[test]
    fn the_natives_of_slice_are_provided_by_the_runtime_library() {
        for name in ["fn_slice_str", "fn_slice_bytes", "fn_slice_walk"] {
            assert!(super::provides(name), "`{name}` is not declared");
        }
        assert!(declares_enum("ClosedEnds"));
    }
}
