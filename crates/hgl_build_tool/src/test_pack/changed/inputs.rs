//! The Rust tests that open files of the repository while they run: programs in HGL (#5637),
//! and the Rust sources that the audit of `unsafe` reads (#5687). Neither the compiler's test
//! descriptors nor Cargo's targets lead from such a file to the test. This list does, for the
//! plan of the changed tests and for the programs of a pull request's pack. A test that embeds
//! a program needs no row: [`super::embedded`] finds it.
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

const CLI_RUST: &str = "hgl_cli-test-hgl_rust";
const DRIVER: &str = "hgl_rust_driver-lib-hgl_rust_driver";
const TARGET: &str = "hgl_rust-lib-hgl_rust";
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
        program: DRIVER,
        test: "tests::generated::captures::a_reference_made_in_a_part_is_written",
        inputs: &["crates/hgl_cli/tests/hgraph/fixtures/captures/review.capture_references.hgl"],
    },
    Reader {
        program: DRIVER,
        test: "tests::generated::captures::an_ended_capture_of_a_chosen_dictionary_is_written",
        inputs: &[
            "crates/hgl_cli/tests/hgraph/fixtures/captures/review.capture_copied_entries.hgl",
        ],
    },
    Reader {
        program: DRIVER,
        test: "tests::generated::captures::the_cheat_sheets_unmatched_switch_is_written",
        inputs: &["docs/cheat-sheet/unmatched_switch.hgl"],
    },
    Reader {
        program: DRIVER,
        test: "tests::packs::the_passing_cases_are_written",
        inputs: &["runtime/rust/ci/passing_cases.toml"],
    },
    Reader {
        program: TARGET,
        test: "tests::the_golden_is_what_is_written_but_for_its_nodes",
        inputs: &["crates/hgl_rust_driver/tests/goldens/scalar/"],
    },
    Reader {
        program: TARGET,
        test: "tests::whole::the_program_that_prints_once",
        inputs: &["crates/hgl_rust_driver/tests/goldens/printed_once/"],
    },
    Reader {
        program: TARGET,
        test: "tests::whole::the_program_with_two_enums_of_one_name",
        inputs: &["crates/hgl_rust_driver/tests/goldens/listed_enums/"],
    },
    Reader {
        program: TARGET,
        test: "tests::composites::a_nullable_struct_can_hold_a_list_and_a_nullable",
        inputs: &["crates/hgl_rust_driver/tests/goldens/book.hgl"],
    },
    Reader {
        program: CLI_RUST,
        test: "a_test_is_not_run_past_a_limit_of_the_command",
        inputs: &["crates/hgl_cli/tests/fixtures/demo.copied_continuation.hgl"],
    },
    // These two are compiled from the kept text.
    Reader {
        program: "hgl_rust_driver-test-printed_once",
        test: "a_generated_graph_prints_once_and_in_order",
        inputs: &["crates/hgl_rust_driver/tests/goldens/printed_once/printed_once.inc"],
    },
    Reader {
        program: "hgl_rust_driver-test-listed_enums",
        test: "each_list_has_the_text_of_its_own_enum",
        inputs: &["crates/hgl_rust_driver/tests/goldens/listed_enums/listed_enums.inc"],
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
        let book = "a_nullable_struct_can_hold_a_list_and_a_nullable";
        let scalar = "the_golden_is_what_is_written_but_for_its_nodes";
        let continuation_limit = "a_test_is_not_run_past_a_limit_of_the_command";
        let passing = "the_passing_cases_are_written";
        let switch = "the_cheat_sheets_unmatched_switch_is_written";
        let prints = "the_program_that_prints_once";
        let enums = "the_program_with_two_enums_of_one_name";
        let engine = "unsafe_stays_in_memory_and_stored";
        let kernel = "unsafe_stays_in_kernel";
        for (diff, expected) in [
            (&b"examples/pricing/pricing.hgl\0"[..], &[pricing][..]),
            (
                b"crates/hgl_rust_driver/tests/goldens/windows.hgl\0",
                &[records],
            ),
            (b"runtime/rust/ci/passing_cases.toml\0", &[passing]),
            (
                b"crates/hgl_rust_driver/tests/goldens/scalar/hgl/scalar.hgl\0",
                &[records, scalar],
            ),
            (
                b"crates/hgl_cli/tests/fixtures/demo.copied_continuation.hgl\0",
                &[continuation_limit],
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
            // #5959: the kept programs, their text and the cheat sheet's file.
            (
                b"crates/hgl_rust_driver/tests/goldens/listed_enums/right.hgl\0",
                &[records, enums],
            ),
            (
                b"crates/hgl_rust_driver/tests/goldens/listed_enums/listed_enums.inc\0",
                &[records, enums, "each_list_has_the_text_of_its_own_enum"],
            ),
            (
                b"crates/hgl_rust_driver/tests/goldens/printed_once/printed_once.hgl\0",
                &[records, prints],
            ),
            (
                b"crates/hgl_rust_driver/tests/goldens/printed_once/printed_once.inc\0",
                &[
                    records,
                    prints,
                    "a_generated_graph_prints_once_and_in_order",
                ],
            ),
            (
                b"crates/hgl_rust_driver/tests/goldens/scalar/hgl/common.hgl\0",
                &[records, scalar],
            ),
            (
                b"crates/hgl_rust_driver/tests/goldens/book.hgl\0",
                &[records, book],
            ),
            (b"docs/cheat-sheet/unmatched_switch.hgl\0", &[switch]),
            (b"docs/cheat-sheet/values.hgl\0", &[]),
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
