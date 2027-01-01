//! The Rust tests that read files of the repository while they run: programs in HGL (#5637),
//! and the Rust sources that the audit of `unsafe` reads (#5687). Neither the compiler's test
//! descriptors nor Cargo's targets lead from such a file to the test. This list does, for the
//! plan of the changed tests and for the programs of a pull request's pack.
//!
//! It holds the tests that need no Cargo: the others run on main alone. The paths are also
//! in the `paths` of `test-changed`, which a list check compares
//! (`list_checks::step_inputs`).

use std::collections::{BTreeMap, BTreeSet};

use super::Pack;

/// A test and what it reads.
pub(crate) struct Reader {
    /// The test program, by its name in the pack.
    pub(crate) program: &'static str,
    /// The full name of the test, as its program lists it.
    pub(crate) test: &'static str,
    /// Files, and folders with a `/` at the end, from the root of the repository.
    pub(crate) inputs: &'static [&'static str],
}

const DRIVER: &str = "hgl_rust_driver-lib-hgl_rust_driver";
/// What reads the sources for the audit of `unsafe`.
const AUDIT: &str = "runtime/rust/tests/common/source_audit.rs";

/// Each such test.
pub(crate) const READERS: &[Reader] = &[
    Reader {
        program: DRIVER,
        test: "tests::generated::inventory::the_record_fixtures_are_written_whole",
        inputs: &[
            "crates/hgl_rust_driver/tests/goldens/",
            "crates/hgl_cli/tests/hgraph/fixtures/outputs/demo.passed_windows.hgl",
            "crates/hgl_cli/tests/hgraph/fixtures/validity/demo.dictionary_whole_reads.hgl",
            "crates/hgl_cli/tests/hgraph/fixtures/values/demo.hooks.hgl",
        ],
    },
    Reader {
        program: DRIVER,
        test: "tests::generated::maps::the_pricing_example_is_written_as_its_readme_says",
        inputs: &["examples/pricing/pricing.hgl"],
    },
    Reader {
        program: DRIVER,
        test: "tests::generated::maps::an_ordinary_let_in_a_graph_is_written",
        inputs: &["crates/hgl_cli/tests/hgraph/fixtures/captures/review.branch_lets.hgl"],
    },
    Reader {
        program: "rust-lib-hgl_engine",
        test: "memory::tests::unsafe_stays_in_memory_and_stored",
        inputs: &["runtime/rust/src/", AUDIT],
    },
    Reader {
        program: "io-lib-hgl_io",
        test: "unsafe_stays_in_kernel",
        inputs: &["runtime/rust/io/src/", AUDIT],
    },
];

/// The readers of any path of this NUL-delimited diff.
pub(in crate::test_pack) fn readers(diff: &[u8]) -> impl Iterator<Item = &'static Reader> + '_ {
    READERS.iter().filter(move |reader| {
        diff.split(|&byte| byte == 0).any(|path| {
            reader.inputs.iter().any(|input| {
                let input = input.as_bytes();
                path == input || (input.ends_with(b"/") && path.starts_with(input))
            })
        })
    })
}

/// The tests that read a path of the diff, by the index of their program in the pack.
pub(super) fn tests(diff: &[u8], pack: &Pack) -> BTreeMap<usize, BTreeSet<&'static str>> {
    let mut tests = BTreeMap::<_, BTreeSet<_>>::new();
    for reader in readers(diff) {
        let mut programs = pack.programs.iter();
        if let Some(index) = programs.position(|program| program.id() == reader.program) {
            tests.entry(index).or_default().insert(reader.test);
        }
    }
    tests
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #5637: a change of a file that tests read starts those tests, and no others.
    #[test]
    fn a_changed_file_names_the_tests_that_read_it() {
        let names = |diff: &[u8]| {
            let tests = readers(diff).map(|reader| reader.test.rsplit("::").next().unwrap());
            tests.collect::<Vec<_>>()
        };
        let records = "the_record_fixtures_are_written_whole";
        let pricing = "the_pricing_example_is_written_as_its_readme_says";
        let engine = "unsafe_stays_in_memory_and_stored";
        let kernel = "unsafe_stays_in_kernel";
        for (diff, expected) in [
            (&b"examples/pricing/pricing.hgl\0"[..], &[pricing][..]),
            (
                b"crates/hgl_rust_driver/tests/goldens/windows.hgl\0",
                &[records],
            ),
            (
                b"README.md\0crates/hgl_rust_driver/tests/goldens/recordings/recordings.hgl\0\
                  examples/pricing/pricing.hgl\0",
                &[records, pricing],
            ),
            (
                b"examples/pricing/README.md\0examples/pricing/backtest.hgl\0",
                &[],
            ),
            (b"crates/hgl_rust_driver/tests/goldens.hgl\0", &[]),
            (b"", &[]),
            // #5687: the audit starts for a source that it reads, in a folder of its own too.
            (b"runtime/rust/src/memory/slab.rs\0", &[engine]),
            (b"runtime/rust/io/src/readiness.rs\0", &[kernel]),
            (
                b"runtime/rust/tests/common/source_audit.rs\0",
                &[engine, kernel],
            ),
            (b"runtime/rust/tests/common/mod.rs\0", &[]),
        ] {
            assert_eq!(names(diff), expected);
        }
    }
}
