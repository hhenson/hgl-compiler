//! `check-lists`: every check of a hand-kept count or list, in one run
//! (hgl-compiler#2694).
//!
//! Name each test of a hand-kept list in [`STATIC`] or [`PINS`]. Cargo runs
//! these early, including ignored tests. The tester runs the same tests from
//! packed programs in a step that each long step needs (#3954). Automatic
//! checks compare the analyser's layer table and release notes with the merge
//! base (#1957, #3963). `check-source-lists` runs only static checks without Git (#4015).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{Result, analyser_layers, packed::children};

mod checkout;
#[cfg(unix)]
pub(crate) use checkout::pin_paths;
#[cfg(unix)]
mod runtime_readers;
#[cfg(unix)]
pub(crate) use runtime_readers::{covers, runtime_programs};
#[cfg(test)]
mod source_tests;
// It reads Rust with `syn`, which this crate has on Unix, as `test_pack` does.
#[cfg(all(test, unix))]
mod step_inputs;

/// The analyser's layer table, from the workspace's root.
const LAYER_TABLE: &str = "crates/hgl_analyser/layers.toml";

/// The test program that holds a check.
#[derive(Clone, Copy)]
enum Program {
    /// A library's own unit tests.
    Lib,
    /// The unit tests of a crate that is a program.
    Bin,
    /// A test target, by its name.
    Test(&'static str),
}

/// The checks of one test program.
struct Check {
    /// The crate name, usually also its directory under `crates/`.
    krate: &'static str,
    program: Program,
    /// The full name of each test, as its program lists it.
    tests: &'static [&'static str],
}

/// The checks that read only the sources and the pins, run on every change.
/// Those of Core's conformance packs take seconds and hold the findings that
/// the sources give on them, so a change that adds or removes a warning
/// there fails here (#2764). They come last, so that a wrong list is reported
/// before them (#3954).
const STATIC: &[Check] = &[
    Check {
        krate: "hgl_engine",
        program: Program::Lib,
        tests: &[
            "memory::tests::the_module_is_at_most_1150_lines",
            "memory::tests::registrations_are_at_most_150_lines",
            "memory::tests::unsafe_stays_in_memory_and_stored",
            "wiring::role_tests::each_scalar_has_its_roles",
        ],
    },
    Check {
        krate: "hgl_engine",
        program: Program::Test("types"),
        tests: &["shared_value_pairs"],
    },
    Check {
        krate: "hgl_test_host",
        program: Program::Lib,
        tests: &["tests::each_scalar_is_recorded_as_its_role_says"],
    },
    Check {
        krate: "hgl_io",
        program: Program::Lib,
        tests: &[
            "the_kernel_boundary_is_at_most_650_lines",
            "unsafe_stays_in_kernel",
        ],
    },
    Check {
        krate: "hgl_net",
        program: Program::Test("layers"),
        tests: &[
            "each_layer_names_only_those_below_it",
            "the_table_has_every_layer",
        ],
    },
    Check {
        krate: "hgl_analyser",
        program: Program::Test("layers"),
        tests: &["the_analyser_matches_its_layer_table"],
    },
    Check {
        krate: "hgl_analyser",
        program: Program::Test("analyser_declarations"),
        tests: &[
            "core::the_core_supplied_is_every_file_of_the_pinned_core",
            "resolution::the_capability_names_are_the_chapters_list",
        ],
    },
    Check {
        krate: "hgl_analyser",
        program: Program::Lib,
        tests: &[
            "boundary::tests::documentation_reads_no_syntax",
            "boundary::tests::only_the_builder_reads_the_syntax_tree",
            "boundary::tests::source_reads_match_their_rows",
            "boundary::tests::no_file_reads_by_exact_span",
            "boundary::tests::written_form_counts_match_their_rows",
            "boundary::tests::token_reads_match_their_rows",
            "boundary::tests::no_file_hides_a_written_form",
            "boundary::tests::converted_readers_must_use_lexical_lookups",
            "boundary::tests::pipeline_names_parsed_files_only_in_its_entry_points",
            "boundary::tests::core_is_parsed_on_exact_lines_of_its_own_file",
        ],
    },
    Check {
        krate: "hgl_program",
        program: Program::Lib,
        tests: &[
            "body::tests::every_node_kind_has_one_tag",
            "body::tests::every_tag_has_a_golden",
            "limits::tests::the_documented_table_is_this_one",
        ],
    },
    Check {
        krate: "hgl_build_tool",
        program: Program::Bin,
        tests: &[
            "analyser_layers::tests::the_checked_in_table_reads",
            "core_target::tests::every_target_is_found_by_its_word_and_has_a_list",
            "file_length::workspace_crates_fit_within_limit",
            "judge::tests::todays_baseline_record_and_rust_list_are_a_pack",
            "judge::tests::todays_hgraph_list_excuses_no_case_that_fails",
            "list_checks::long_steps_need_the_list_checks",
            "list_checks::pull_request_steps_use_their_own_pack",
            "list_checks::no_sdk_case_is_in_both_lists",
            "list_checks::release_paths_select_the_release_note_check",
            "list_checks::runtime_builds_and_tests_follow_the_same_inputs",
            "list_checks::step_inputs::each_program_that_takes_in_a_runtime_file_is_listed",
            "list_checks::step_inputs::the_changed_tests_start_for_each_file_they_read",
            "list_checks::step_inputs::the_document_steps_start_for_each_file_a_case_reads",
            "list_checks::step_inputs::the_filters_leave_out_what_the_steps_cannot_see",
            "list_checks::step_inputs::the_native_gates_only_exclude_standalone_rust_tests",
            "list_checks::step_inputs::the_runtime_steps_start_for_each_file_they_read",
            "list_checks::step_inputs::the_rust_driver_step_starts_for_each_file_it_reads",
            "list_checks::the_constant_reader_only_shrinks",
            "packed::integration_waits_for_the_core_half_alone",
            "packed::full_sdk_requires_the_serial_integration_list",
            "packed::split_steps_cover_the_packed_gate",
            "packed::the_linux_gates_take_kept_objects",
            "packed::the_workspace_tests_and_the_pins_have_cargo_groups_of_their_own",
            "records::tests::a_list_of_accepted_differences_gives_each_a_reason_and_an_issue",
            "records::tests::rust_pending_cases_are_in_the_baseline_record",
            "release::reuse::tests::jobs_that_build_the_tool_check_out_the_submodules",
            "release::reuse::tests::verifiers_match_publish_dependencies",
            "test_pack::order::every_listed_program_has_its_source",
            "test_pack::selection::tests::a_program_of_unit_tests_names_its_modules_as_the_source_does",
            "test_pack::selection::tests::every_program_of_unit_tests_has_its_source",
            "test_pack::sdk_fixtures::tests::each_suite_is_named_by_its_folder",
            "test_pack::sdk_fixtures::tests::the_steps_build_as_the_gate_does",
        ],
    },
    Check {
        krate: "hgl_build_tool",
        program: Program::Test("baseline"),
        tests: &[
            "the_configurations_are_those_of_the_program",
            "the_engine_publishes_what_hgraph_does",
        ],
    },
    Check {
        krate: "hgl_cli",
        program: Program::Test("explain"),
        tests: &[
            "the_program_carries_every_chapter_of_the_pins",
            "every_rule_of_the_pins_is_found",
            "every_code_and_each_rule_it_cites_is_found",
        ],
    },
    Check {
        krate: "hgl_cli",
        program: Program::Test("rule_table"),
        tests: &[
            "shared_rule_head_scripts_are_byte_identical_where_both_pins_have_them",
            "the_table_lists_exactly_the_rules_the_pinned_documents_define",
            "every_row_names_a_known_stage_and_state_once",
            "a_done_or_partial_row_names_a_rule_its_stage_cites",
            "the_rows_of_a_rule_are_together_and_a_family_is_in_order",
        ],
    },
    Check {
        krate: "hgl_cli",
        program: Program::Test("documents"),
        tests: &[
            "the_workspace_has_checked_documents",
            "shown_code_is_in_the_sources",
            "cited_rules_are_defined_and_linked",
            "console_fences_are_commands_of_hgl",
            "every_example_has_its_sections",
            "the_index_links_every_example_once",
            "the_cheat_sheets_tables_show_its_sources",
            "the_cheat_sheet_links_every_page",
            "documentation_links_and_headings_resolve",
            "architecture_index_links_every_stage_document",
        ],
    },
    Check {
        krate: "hgl_cli",
        program: Program::Test("format"),
        tests: &["the_examples_have_the_layout"],
    },
    Check {
        krate: "hgl_cli",
        program: Program::Test("hgraph"),
        tests: &[
            "documents::each_case_names_the_files_that_it_reads",
            "documents::every_checked_document_has_an_ignored_test",
        ],
    },
    Check {
        krate: "hgl_cli",
        program: Program::Test("target_boundary"),
        tests: &["cli_sources_do_not_name_target_dependencies"],
    },
    Check {
        krate: "hgl_diagnostics",
        program: Program::Test("catalogue"),
        tests: &[
            "the_categories_are_the_chapters_list",
            "the_source_codes_are_the_chapters_rows",
            "the_warning_codes_are_the_chapters_rows",
            "only_listed_execution_codes_are_source_codes",
        ],
    },
    Check {
        krate: "hgl_doc",
        program: Program::Test("published"),
        tests: &["a_declarations_expect_lines_are_in_the_model"],
    },
    Check {
        krate: "hgl_format",
        program: Program::Test("dependencies"),
        tests: &["the_formatter_uses_only_the_crates_below_it"],
    },
    Check {
        krate: "hgl_format",
        program: Program::Test("corpus"),
        tests: &["std_keeps_its_program_at_each_width"],
    },
    Check {
        krate: "hgl_hgraph",
        program: Program::Test("emit"),
        tests: &["file_order::every_sdk_folder_has_a_file_order_test"],
    },
    Check {
        krate: "hgl_hgraph",
        program: Program::Test("fixture_list"),
        tests: &["eval_run_fixtures_are_marked"],
    },
    Check {
        krate: "hgl_hgraph",
        program: Program::Test("graph_boundary"),
        tests: &["graph_form_reads_match_the_table"],
    },
    Check {
        krate: "hgl_hgraph",
        program: Program::Lib,
        tests: &[
            "emit::names::tests::an_operation_is_named_by_what_it_takes",
            "emit::reasons::tests::catalogues_match_their_refusal_sites",
            "runtime::tests::the_listed_enums_are_those_of_core_that_the_common_header_declares",
            "runtime::tests::the_library_declares_each_operation_the_target_says_it_does",
        ],
    },
    Check {
        krate: "hgl_lower",
        program: Program::Lib,
        tests: &[
            "operations::tests::the_list_is_every_native_function_of_the_pinned_core",
            "operations::tests::every_native_function_is_its_own_operation",
        ],
    },
    Check {
        krate: "hgl_lower",
        program: Program::Test("lower"),
        tests: &["reasons::every_reason_names_its_issue_or_says_why_not"],
    },
    Check {
        krate: "hgl_lexer",
        program: Program::Test("spec_tables"),
        tests: &[
            "reserved_words_are_the_chapters_list",
            "symbols_are_the_punctuation_production",
            "every_lexical_code_is_catalogued",
            "every_catalogued_lexical_code_is_known",
        ],
    },
    Check {
        krate: "hgl_lexer",
        program: Program::Test("corpus"),
        tests: &["the_specification_corpus_lexes_cleanly"],
    },
    Check {
        krate: "hgl_parser",
        program: Program::Test("grammar"),
        tests: &[
            "the_grammar_fixture_matches_the_pinned_chapters",
            "every_kind_of_node_is_reached",
        ],
    },
    Check {
        krate: "hgl_parser",
        program: Program::Test("corpus"),
        tests: &["the_specification_corpus_parses_cleanly"],
    },
    Check {
        krate: "hgl_rust",
        program: Program::Lib,
        tests: &[
            "natives::tests::every_entry_is_a_native_candidate_of_core",
            "natives::tests::every_rust_body_has_one_operation",
            "natives::tenors::each_native_has_edges_and_seeded_cases",
            "tests::limits::a_node_has_at_most_twelve_inputs",
            "tests::limits::a_node_with_a_text_or_a_list_has_at_most_twelve_settings",
            "tests::limits::a_source_with_a_text_or_a_list_has_at_most_twelve_settings",
            "tests::limits::a_lifted_function_has_at_most_twelve_of_each",
            "tests::limits::a_map_splits_at_most_four_collections",
        ],
    },
    Check {
        krate: "hgl_rust",
        program: Program::Test("boundary"),
        tests: &["no_source_reads_an_expression_or_a_callee"],
    },
    Check {
        krate: "hgl_rust",
        program: Program::Test("runtime"),
        tests: &[
            "the_carried_crates_have_the_dependencies_their_manifests_name",
            "the_oldest_rust_is_the_one_this_repository_pins",
        ],
    },
    Check {
        krate: "hgl_rust_driver",
        program: Program::Lib,
        tests: &[
            "tests::the_manifests_name_every_package_and_its_place",
            "tests::packs::the_passing_cases_list_has_unique_names",
            "tests::shared_runtime::the_engine_pack_is_made_as_the_rust_driver_step_needs_it",
            "tests::generated::inventory::the_listed_fixtures_are_those_there",
        ],
    },
    Check {
        krate: "hgl_analyser",
        program: Program::Test("analyser_declarations"),
        tests: &[
            "body_tree::every_clean_parse_of_the_corpus_lowers_without_gaps",
            "corpus::each_conformance_pack_module_assembles_from_its_parts",
            "corpus::the_conformance_rejections_are_rejected_as_annotated",
            "corpus::the_example_lists_are_sorted",
        ],
    },
    Check {
        krate: "hgl_rust_driver",
        program: Program::Lib,
        tests: &["tests::packs::the_passing_cases_are_written"],
    },
];

/// The checks selected by the `check-lists-pins` paths in `tests.toml`.
const PINS: &[Check] = &[
    Check {
        krate: "hgl_analyser",
        program: Program::Test("analyser_declarations"),
        tests: &["corpus::every_example_module_is_accepted_but_for_its_stated_rejections"],
    },
    Check {
        krate: "hgl_cli",
        program: Program::Test("check"),
        tests: &["each_conformance_pack_is_its_own_module"],
    },
];

/// Which checks to run.
#[derive(Clone, Copy)]
pub(crate) enum Selection {
    /// Those of [`STATIC`], the layer table against the base's, and those of
    /// [`PINS`] when a pin or a list that follows it changes.
    Auto,
    /// Only the fast checks.
    Static,
    /// Only the checks that follow the pins.
    Pins,
}

/// Where the test programs come from.
pub(crate) enum Source {
    /// Cargo builds them, with these further options of `cargo test`.
    Cargo(Vec<OsString>),
    /// They are built: this directory holds each as `crate-kind-target`, the
    /// names that `recipe.toml` packs them under.
    Built(PathBuf),
}

/// Runs the selected checks and says whether every one of them passed.
pub(crate) fn check(selection: Selection, base: &str, source: &Source) -> Result<bool> {
    // The tool is a crate two levels below the workspace's root.
    let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    // A packed tree of sources is no Git checkout: it has no pin to hold the
    // sources to.
    if root.join(".git").exists() {
        if cfg!(unix)
            && !Command::new("sh")
                .arg("scripts/check-python.sh")
                .current_dir(&root)
                .status()?
                .success()
        {
            return Ok(false);
        }
        let unpinned = checkout::unpinned(&root)
            .ok_or("`git submodule status` failed: whether spec/ is at its pins is unknown")?;
        for path in &unpinned {
            eprintln!(
                "check-lists: {path} is not checked out at its pin, which the checks read: run \
                 `git submodule update --init`, or `git add {path}` to pin what is checked out"
            );
        }
        if !unpinned.is_empty() {
            return Ok(false);
        }
    }
    let run_group = |checks| match source {
        Source::Cargo(options) => {
            // The formal checks use the features of the whole workspace.
            let mut command = cargo_test();
            command.current_dir(&root).arg("--workspace");
            run_cargo(command, checks, options)
        }
        Source::Built(directory) => run_built(&root, checks, directory),
    };
    match selection {
        Selection::Static => run_group(STATIC),
        Selection::Pins => run_group(PINS),
        Selection::Auto => {
            let (commit, table) = checkout::base_file(&root, base, LAYER_TABLE)?;
            if !hgl_release_notes::check(&root, base)? {
                return Ok(false);
            }
            let pins = checkout::pins_differ(&root, &commit)?;
            let mut passed = run_group(STATIC)?;
            if pins {
                passed &= run_group(PINS)?;
            } else {
                println!("check-lists: pins and related lists unchanged, skipping pins checks");
            }
            let mut file = tempfile::NamedTempFile::new()?;
            file.write_all(table.as_bytes())?;
            Ok(passed & analyser_layers::check(&root.join(LAYER_TABLE), file.path())?)
        }
    }
}

/// List or run source checks in the caller's tree, even if its Git store is absent.
pub(crate) fn check_sources(list: bool, names: &[String]) -> Result<bool> {
    if list {
        for name in STATIC.iter().flat_map(|check| check.tests) {
            println!("{name}");
        }
        return Ok(true);
    }
    let selected = source_checks(names)?;
    println!(
        "check-source-lists: skipping pin verification, pin tests, tracked Python file check and base comparison (no Git)"
    );
    // Cargo applies --lib and every --test to all packages in a command.
    // Keep each package with its own targets, even when two have the same name.
    let mut passed = true;
    for (package, checks) in selected {
        let mut command = cargo_test();
        command.args(["-p", package]);
        passed &= run_cargo(command, &checks, &[])?;
    }
    Ok(passed)
}

/// Select exact names before starting Cargo so an unknown name cannot pass
/// by running zero tests. A shared name selects each of its programs.
fn source_checks(names: &[String]) -> Result<BTreeMap<&'static str, Vec<Check>>> {
    let mut wanted: BTreeSet<_> = names.iter().map(String::as_str).collect();
    let mut selected = BTreeMap::new();
    for check in STATIC {
        for name in check.tests {
            if names.is_empty() || names.iter().any(|n| n == name) {
                wanted.remove(name);
                let package = selected.entry(check.krate).or_insert_with(Vec::new);
                // Borrow one name as a slice and keep its original crate and program.
                package.push(Check {
                    tests: std::slice::from_ref(name),
                    ..*check
                });
            }
        }
    }
    if let Some(name) = wanted.first() {
        return Err(format!("unknown source check `{name}`: see check-source-lists --list").into());
    }
    Ok(selected)
}

fn cargo_test() -> Command {
    // Cargo sets `CARGO` for a program that `cargo run` starts.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.args(["test", "--locked", "--no-fail-fast"]);
    command
}

/// Run the selected programs in one Cargo invocation.
fn run_cargo(mut command: Command, checks: &[Check], options: &[OsString]) -> Result<bool> {
    let mut targets = BTreeSet::new();
    let (mut lib, mut bins) = (false, BTreeSet::new());
    for check in checks {
        match check.program {
            Program::Lib => lib = true,
            Program::Bin => {
                bins.insert(check.krate);
            }
            Program::Test(name) => {
                targets.insert(name);
            }
        }
    }
    if lib {
        command.arg("--lib");
    }
    for name in bins {
        command.args(["--bin", name]);
    }
    for name in targets {
        command.args(["--test", name]);
    }
    command.args(options).arg("--");
    run(
        command,
        checks
            .iter()
            .flat_map(|check| check.tests)
            .copied()
            .collect(),
    )
}

/// Finds a check's crate in the workspace, including the Rust runtime.
fn crate_dir(root: &Path, krate: &str) -> PathBuf {
    match krate {
        "hgl_engine" => root.join("runtime/rust"),
        "hgl_io" => root.join("runtime/rust/io"),
        "hgl_net" => root.join("runtime/rust/net"),
        "hgl_test_host" => root.join("runtime/rust/test_host"),
        _ => root.join("crates").join(krate),
    }
}

/// The name under which a pack holds a check's program.
fn packed_name(check: &Check) -> String {
    let (kind, target) = match check.program {
        Program::Lib => ("lib", check.krate),
        Program::Bin => ("bin", check.krate),
        Program::Test(name) => ("test", name),
    };
    let crate_dir = crate_dir(Path::new(""), check.krate);
    let directory = crate_dir.file_name().unwrap().to_string_lossy();
    format!("{directory}-{kind}-{target}")
}

/// Harnesses required by the pull request's list checks, in archive spelling.
#[cfg(unix)]
pub(crate) fn pack_programs(root: &Path, base: &str) -> Result<BTreeSet<String>> {
    let mut programs = STATIC.iter().map(packed_name).collect::<BTreeSet<_>>();
    if cfg!(target_os = "linux") && checkout::pins_differ(root, base)? {
        programs.extend(PINS.iter().map(packed_name));
    }
    Ok(programs)
}

/// The tests of the packed `program` that `check-lists --no-pins` runs.
#[cfg(unix)]
pub(crate) fn static_tests(program: &str) -> Vec<&'static str> {
    STATIC
        .iter()
        .filter(|check| packed_name(check) == program)
        .flat_map(|check| check.tests)
        .copied()
        .collect()
}

/// One program can hold two groups of checks, and two crates can each have a
/// program of one name.
#[cfg(unix)]
#[test]
fn static_tests_are_those_of_the_one_program() {
    let analyser = static_tests("hgl_analyser-test-analyser_declarations");
    assert!(analyser.contains(&"resolution::the_capability_names_are_the_chapters_list"));
    assert!(analyser.contains(&"corpus::the_conformance_rejections_are_rejected_as_annotated"));
    let parser = static_tests("hgl_parser-test-corpus");
    assert_eq!(parser, ["the_specification_corpus_parses_cleanly"]);
    assert!(static_tests("rust-lib-hgl_engine").len() > 1);
    let host = static_tests("test_host-lib-hgl_test_host");
    assert_eq!(host, ["tests::each_scalar_is_recorded_as_its_role_says"]);
    assert!(static_tests("hgl_parser-doc-hgl_parser").is_empty());
}

/// The files of the analyser's reader of constants from source, by path under `source`,
/// with their lines: `constant.rs` and what is below `constant/` but for its tests. A
/// file or directory that is gone has no entry.
#[cfg(test)]
fn constant_reader(source: &Path) -> Result<BTreeMap<String, u64>> {
    let mut files = BTreeMap::new();
    for entry in walkdir::WalkDir::new(source) {
        let path = entry?.into_path();
        let file = path.strip_prefix(source)?;
        let reader = file == Path::new("constant.rs")
            || file.starts_with("constant") && !file.starts_with("constant/tests");
        if reader && file.extension().is_some_and(|extension| extension == "rs") {
            let lines = std::fs::read_to_string(&path)?.lines().count();
            // A path's parts are joined by `/` on every host.
            let parts: Vec<_> = file.iter().map(|part| part.to_string_lossy()).collect();
            files.insert(parts.join("/"), u64::try_from(lines)?);
        }
    }
    Ok(files)
}

/// Each row of `[constant_reader]` in [`LAYER_TABLE`] is exactly what its file holds. The
/// evaluator of typed code replaces that reader, so `analyser_layers` lets a row only fall
/// or go against the base's table (#5554).
#[test]
fn the_constant_reader_only_shrinks() -> Result<()> {
    let analyser = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../hgl_analyser");
    let table = std::fs::read_to_string(analyser.join("layers.toml"))?;
    let rows = analyser_layers::Summary::parse(&table)?
        .constant_reader
        .ok_or("layers.toml has no section `constant_reader`")?;
    assert_eq!(
        constant_reader(&analyser.join("src"))?,
        rows,
        "the lines of the constant reader (left) differ from [constant_reader] in \
         crates/hgl_analyser/layers.toml (right): lower a row to what its file holds, remove \
         the row of a deleted file, and put code that would raise one elsewhere (#5554)"
    );
    Ok(())
}

#[test]
fn a_deleted_file_of_the_constant_reader_has_no_entry() -> Result<()> {
    let source = tempfile::tempdir()?;
    let source = source.path();
    std::fs::create_dir_all(source.join("constant/tests"))?;
    for (file, text) in [
        ("constant.rs", "a\nb\n"),
        ("constant_values.rs", "a\n"),
        ("constant/parts.rs", "a\n"),
        ("constant/tests/mod.rs", "a\n"),
    ] {
        std::fs::write(source.join(file), text)?;
    }
    let entry = |file: &str, lines| (file.to_owned(), lines);
    let both = BTreeMap::from([entry("constant.rs", 2), entry("constant/parts.rs", 1)]);
    assert_eq!(constant_reader(source)?, both);
    std::fs::remove_dir_all(source.join("constant"))?;
    assert_eq!(
        constant_reader(source)?,
        BTreeMap::from([entry("constant.rs", 2)])
    );
    std::fs::remove_file(source.join("constant.rs"))?;
    assert_eq!(constant_reader(source)?, BTreeMap::new());
    Ok(())
}

#[test]
fn harness_output_names_only_the_passing_tests() {
    let log = "test shared ... ok
test slow ... ignored, nightly
     Running nested (target/debug/tests/two-test-b)
test broken ... FAILED
test shared_more ... ok
";
    let passes: Vec<_> = log.lines().filter_map(passed_name).collect();
    assert_eq!(passes, ["shared", "shared_more"]);
}

/// The test that a line of libtest reports as passed.
pub(crate) fn passed_name(line: &str) -> Option<&str> {
    line.trim_end()
        .strip_prefix("test ")?
        .strip_suffix(" ... ok")
}

/// Run every check in its own packed harness, also after one has failed.
fn run_built(root: &Path, checks: &[Check], directory: &Path) -> Result<bool> {
    let directory = std::path::absolute(directory)?;
    for check in checks {
        let program = packed_name(check);
        if !directory.join(&program).is_file() {
            return Err(format!("Test pack is missing program {program}.").into());
        }
    }
    let mut passed = true;
    for check in checks {
        let program = packed_name(check);
        println!("     Running check-lists ({program})");
        let mut command = Command::new(directory.join(&program));
        // cargo run supplies the tool's manifest directory, which would
        // override each local harness's own compiled path (#2548).
        command
            .current_dir(crate_dir(root, check.krate))
            .env_remove("CARGO_MANIFEST_DIR");
        passed &= run(command, check.tests.to_vec())?;
    }
    Ok(passed)
}

/// Require each exact pass because libtest accepts a filter that
/// matches nothing. A renamed check must still fail the gate.
fn run(mut command: Command, mut missing: Vec<&str>) -> Result<bool> {
    command
        .args(["--exact", "--include-ignored"])
        .args(&missing)
        .stdout(Stdio::piped());
    let mut child = children::spawn(&mut command).map_err(|error| {
        format!(
            "could not start {}: {error}",
            command.get_program().to_string_lossy()
        )
    })?;
    let output = child.stdout.take().expect("the output is piped");
    for line in BufReader::new(output).split(b'\n') {
        let line = String::from_utf8_lossy(&line?).into_owned();
        println!("{line}");
        // Consume one occurrence, even if two programs share a test name.
        if let Some(name) = passed_name(&line)
            && let Some(i) = missing.iter().position(|&wanted| wanted == name)
        {
            missing.swap_remove(i);
        }
    }
    let status = children::wait(child)?;
    for name in &missing {
        eprintln!("check-lists: `{name}` did not pass");
    }
    Ok(status.success() && missing.is_empty())
}

/// #3954: a wrong list fails the run before a long program starts. A step
/// whose need did not run does not run either, so `check-lists` itself may be
/// left out of no run.
#[test]
fn long_steps_need_the_list_checks() {
    let tests: toml::Value = toml::from_str(include_str!("../../../tests.toml")).unwrap();
    let steps = tests["step"].as_array().unwrap();
    let lists = steps
        .iter()
        .find(|s| s["name"].as_str() == Some("check-lists"));
    let lists = lists.expect("the step check-lists");
    // All that a step does before its last command: what it unpacks.
    let unpacked = |step: &toml::Value| {
        let (unpack, _) = step["run"].as_str().unwrap().rsplit_once(" && ").unwrap();
        unpack.to_owned()
    };
    let mut long = 0;
    for step in steps {
        let name = step["name"].as_str().unwrap();
        let minutes = step["time"].as_str().unwrap().strip_suffix('m');
        let minutes: u32 = minutes.expect("a limit in minutes").parse().unwrap();
        if matches!(name, "check-lists" | "pr-check-lists") {
            assert!(minutes <= 20, "{name} is a long step itself");
            continue;
        }
        let lists_passed = step["run"].as_str().unwrap().contains("--lists-passed");
        if minutes > 20 || lists_passed {
            let needs = step["needs"].as_array().unwrap();
            let required = if name.starts_with("pr-") {
                "step:pr-check-lists"
            } else {
                "step:check-lists"
            };
            assert!(
                needs.iter().any(|n| n.as_str() == Some(required)),
                "{name} does not need {required}"
            );
        }
        // Only the same programs, built with the same features, have passed.
        assert!(
            !lists_passed || unpacked(step) == unpacked(lists),
            "{name} leaves out list checks that `check-lists` did not run"
        );
        long += u32::from(minutes > 20);
    }
    assert!(long > 0, "no long step");
    for filter in ["paths", "platforms"] {
        assert!(lists.get(filter).is_none(), "check-lists has `{filter}`");
    }
    // It runs on each occasion of the test programs, which it needs.
    let build: toml::Value = toml::from_str(include_str!("../../../recipe.toml")).unwrap();
    let programs = build["step"].as_array().unwrap().iter();
    let mut programs = programs.filter(|s| s["name"].as_str() == Some("test-programs"));
    assert_eq!(
        lists.get("on"),
        programs.next().unwrap().get("on"),
        "check-lists"
    );
}

/// #4900: validate both recipes, including grants and time limits, against
/// the steps that supply the full pack. Exercise generation during the pause.
#[test]
fn pull_request_steps_use_their_own_pack() -> Result<()> {
    crate::pr_steps::check(
        include_str!("../../../recipe.toml"),
        include_str!("../../../tests.toml"),
    )
}

/// #4046: the builder checks the release notes of a pull request that changes any path that
/// makes a release run.
#[test]
fn release_paths_select_the_release_note_check() {
    let build: toml::Value = toml::from_str(include_str!("../../../recipe.toml")).unwrap();
    let tests: toml::Value = toml::from_str(include_str!("../../../tests.toml")).unwrap();
    let steps = build["step"].as_array().unwrap();
    let step = steps
        .iter()
        .find(|s| s["name"].as_str() == Some("check-release-notes"));
    let step = step.expect("the step check-release-notes");
    // A step without `on` runs for each trigger.
    if let Some(on) = step.get("on") {
        let on = on.as_array().unwrap();
        assert!(
            on.iter().any(|t| t.as_str() == Some("pull-request")),
            "check-release-notes does not run for a pull request"
        );
    }
    let selected = step["paths"].as_array().unwrap();
    for path in tests["release"]["paths"].as_array().unwrap() {
        let wanted = format!("{}/**", path.as_str().unwrap());
        assert!(
            selected.iter().any(|p| p.as_str() == Some(&wanted)),
            "check-release-notes does not run for {wanted}"
        );
    }
}

/// An SDK case runs in one of the three lists (#4146, #4398).
/// Each list, including the gate's runtime subset, is in byte order
/// (`LC_ALL=C sort`), so that two changes seldom add at the same place.
#[test]
fn no_sdk_case_is_in_both_lists() {
    let gate = include_str!("../../hgl_cli/tests/hgraph/gate.txt");
    let integration = include_str!("../../hgl_cli/tests/hgraph/integration.txt");
    let remaining = include_str!("../../hgl_cli/tests/hgraph/remaining.txt");
    let runtime = include_str!("../../hgl_cli/tests/hgraph/runtime.txt");
    for (list, text) in [
        ("gate.txt", gate),
        ("integration.txt", integration),
        ("remaining.txt", remaining),
        ("runtime.txt", runtime),
    ] {
        let names: Vec<_> = text.lines().collect();
        let unsorted = names.windows(2).find(|p| p[0] >= p[1]);
        assert!(
            unsorted.is_none(),
            "{list}: out of order or repeated: {unsorted:?}"
        );
    }
    let mut names: Vec<_> = gate
        .lines()
        .chain(integration.lines())
        .chain(remaining.lines())
        .collect();
    names.sort_unstable();
    let twice: Vec<_> = names.windows(2).filter(|p| p[0] == p[1]).collect();
    assert!(twice.is_empty(), "listed twice: {twice:?}");
}

/// The name, host and step of each standalone runtime build and of its CTest.
#[cfg(test)]
fn runtime_steps<'a>(
    build: &'a toml::Value,
    tests: &'a toml::Value,
) -> Vec<(String, &'static str, &'a toml::Value)> {
    let mut found = Vec::new();
    for (host, prefix) in [("linux", ""), ("macos", "macos-")] {
        for mode in ["plain", "sanitize"] {
            for (plan, suffix) in [(build, ""), (tests, "-test")] {
                let name = format!("{prefix}runtime-{mode}{suffix}");
                let mut steps = plan["step"].as_array().unwrap().iter();
                let step = steps.find(|s| s["name"].as_str() == Some(&name));
                let step = step.unwrap_or_else(|| panic!("the step {name}"));
                found.push((name, host, step));
            }
        }
    }
    found
}

/// Both modes on both hosts must build the archive whenever CTest asks for it (#3791).
#[test]
fn runtime_builds_and_tests_follow_the_same_inputs() {
    let build: toml::Value = toml::from_str(include_str!("../../../recipe.toml")).unwrap();
    let tests: toml::Value = toml::from_str(include_str!("../../../tests.toml")).unwrap();
    // Presence of inert makes the planner run everything on an unknown path.
    assert!(build["inert"].is_array());
    let mut inputs = None;
    let mut occasions = None;
    for (name, host, step) in runtime_steps(&build, &tests) {
        assert_eq!(
            step["platforms"].as_array().unwrap(),
            &[toml::Value::from(host)]
        );
        let on = step["on"].as_array().unwrap();
        assert_eq!(occasions.get_or_insert(on), &on, "{name}");
        let paths = step["paths"].as_array().unwrap();
        assert_eq!(inputs.get_or_insert(paths), &paths, "{name}");
        for required in [
            "runtime/hgraph/**",
            "HGRAPH_TAG",
            "HGRAPH_COMMIT",
            "HGRAPH_SOURCE_TREE",
            "crates/hgl_build_tool/check-sdk-stamp",
            "crates/hgl_build_tool/src/bin/hgl_sdk_stamp.rs",
            "crates/hgl_stamp_and_path/src/**",
        ] {
            assert!(
                paths.iter().any(|p| p.as_str() == Some(required)),
                "{name}: {required}"
            );
        }
    }

    // #5317, #5426: on each host a pull request builds the C++ test files that it changes.
    for (host, prefix) in [("linux", ""), ("macos", "macos-")] {
        // The owner's pause of 2 January 2027: a pull request compiles them, a manual run runs them.
        for (plan, suffix, on) in [
            (&build, "", &["pull-request", "workflow-dispatch"][..]),
            (&tests, "-test", &["workflow-dispatch"]),
        ] {
            let name = format!("{prefix}runtime-changed{suffix}");
            let mut steps = plan["step"].as_array().unwrap().iter();
            let step = steps.find(|s| s["name"].as_str() == Some(&name));
            let step = step.unwrap_or_else(|| panic!("the step {name}"));
            for (key, wanted) in [
                ("platforms", &[host][..]),
                ("on", on),
                (
                    "paths",
                    &[
                        "runtime/hgraph/tests/*_tests.cpp",
                        "scripts/pack/build-changed-runtime",
                        "scripts/pack/changed-runtime-tests",
                    ],
                ),
            ] {
                let found = step[key].as_array().unwrap().iter();
                let found: Vec<_> = found.filter_map(toml::Value::as_str).collect();
                assert_eq!(found, wanted, "{name}: {key}");
            }
        }
    }
    // A landing group runs none of them, and is known as in the other pull-request steps.
    let script = include_str!("../../../scripts/pack/build-changed-runtime");
    assert!(script.contains(&format!("if {}; then", crate::pr_steps::GROUP)));
}
