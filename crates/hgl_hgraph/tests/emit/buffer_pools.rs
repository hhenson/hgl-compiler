//! Buffer pools (TIME-13): a constant that is one, made once in each run,
//! `inject buffer_pool`, the pool a `bind` gives a native adaptor, and the
//! header that gives it to the author's C++.
//!
//! The pinned core has no `BufferPool` yet (hgl_core#825). These tests read
//! core with its two declarations put in.

use hgl_diagnostics::{Diagnostics, render};
use hgl_hgraph::Output;
use hgl_hgraph::provider::{Committed, ProviderFiles, marked, providers};

use crate::read_program;

/// What hgl_core#825 adds to core's `capabilities.hgl`.
const POOLS: &str = "
export native type BufferPool {
    used_bytes: i64
    kept_bytes: i64
}
export native const fn make_buffer_pool{
    buffer_size: i64 = 8_192,
    low_water_mark: i64 = 2_097_152,
    high_water_mark: i64 = 4_194_304
}() -> BufferPool
";

/// The channel and the native adaptor of each module here.
const LINK: &str = "module m
feed heard() -> i64
channel wire() -> i64
native adaptor link{host: str, pool: BufferPool? = null} serves wire
adaptor reader serves heard { heard = wire() }
fn listened() -> i64 => heard()
const FEEDS: BufferPool = make_buffer_pool{buffer_size: 65_536, high_water_mark: 67_108_864}()
";

/// The program of module `m`, whose text is `source`.
#[track_caller]
fn program(source: &str) -> hgl_analyser::Program {
    let core = hgl_analyser::CORE_FILES.map(|(name, text)| {
        // Nothing is added once core has it.
        let last = name.ends_with("capabilities.hgl") && !text.contains("make_buffer_pool");
        (name, format!("{text}{}", if last { POOLS } else { "" }))
    });
    let core = core.iter().map(|(name, text)| (*name, text.as_str()));
    let (sources, program, diagnostics) =
        read_program(std::iter::once(("m.hgl", source)).chain(core));
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    program
}

/// What the target writes of `source`, whose provider's header is
/// `committed`, and what it reports.
#[track_caller]
fn written(source: &str, committed: Committed) -> (Output, Vec<String>) {
    let program = program(source);
    let mut diagnostics = Diagnostics::new();
    let lowered = hgl_lower::lower(
        &program,
        hgl_hgraph::CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let files = ProviderFiles {
        root: &|_| Ok("/lib".to_string()),
        header: &|_| committed,
    };
    let output = hgl_hgraph::transpile(&lowered, &|_| "m.hgl".to_string(), files, &mut diagnostics);
    let said = diagnostics.as_slice().iter();
    let said = said.map(|one| one.message.clone()).collect();
    (output, said)
}

/// The C++ of module `m`, all of which is written.
#[track_caller]
fn unit(source: &str) -> String {
    let (output, said) = written(source, Committed::Format(hgl_hgraph::provider::FORMAT));
    assert_eq!(said, [""; 0]);
    let texts: Vec<&str> = output.files.iter().map(|file| file.text.as_str()).collect();
    texts.join("\n")
}

/// `line` is written, and as often as `times`.
#[track_caller]
fn has(unit: &str, line: &str, times: usize) {
    assert_eq!(unit.matches(line).count(), times, "`{line}` in:\n{unit}");
}

/// TIME-13, condition 3: "A constant that is a pool is one pool in each run,
/// and every read of its name there is that pool." No `static` holds one, as
/// a program may have several runs.
#[test]
fn a_constant_that_is_a_pool_is_read_through_the_run() {
    let unit = unit(
        "module m
const FEEDS: BufferPool = make_buffer_pool{buffer_size: 65_536}()
const OTHER: BufferPool = FEEDS
const fn used(pool: BufferPool) -> i64 => pool.used_bytes
fn node(x: i64) -> i64 {
    inject buffer_pool
    start { let at_start = used(buffer_pool) }
    when {
        let feeds = FEEDS
        return used(OTHER) + feeds.kept_bytes + buffer_pool.kept_bytes
    }
}
",
    );
    has(&unit, "static const char which_{};", 2);
    has(
        &unit,
        "return ::hglrt::run_pools::constant(&which_, [&]() -> ::hglrt::BufferPool { return \
         ::hglrt::fn_make_buffer_pool(65536, 2097152, 4194304); });",
        1,
    );
    has(&unit, "::hglrt::BufferPool value_", 0);
    has(
        &unit,
        "const ::hglrt::BufferPool buffer_pool_hgl = ::hglrt::run_pools::own();",
        2,
    );
    has(&unit, "const ::hglrt::BufferPool& pool_hgl", 2);
    has(&unit, ".used_bytes()", 1);
    has(&unit, ".kept_bytes()", 2);
}

/// TIME-13, condition 3: a `bind` of a test holds for each of its runs. "An
/// option given `FEEDS` is then, in each run, that run's `FEEDS`, and a call
/// of `make_buffer_pool` ... makes a new pool for each run." So each run opens
/// its pools before the first option, and joins them.
#[test]
fn each_run_of_a_test_gives_an_adaptor_its_own_pool() {
    let source = format!(
        "{LINK}
integration_test two_runs {{
    bind reader at \"a\"
    bind link{{host: \"a\", pool: FEEDS}} at \"a\"
    bind link{{host: \"b\", pool: make_buffer_pool()}} at \"b\"
    bind link{{host: \"c\", pool: make_buffer_pool()}} at \"c\"
    bind link{{host: \"d\"}} at \"d\"
    let first = run{{length: 1ms}} at_a()
    let second = run{{length: 1ms}} at_a()
}}
fn at_a() -> i64 => heard{{path: \"a\"}}()
"
    );
    let unit = unit(&source);
    has(&unit, "const ::hglrt::run_pools pools_;", 2);
    for run in unit.split("const ::hglrt::run_pools pools_;").skip(1) {
        let first = run.find("Adaptors adaptors_;").expect("the adaptors");
        let option = run.find("option_").expect("an option");
        assert!(first < option, "{run}");
    }
    has(
        &unit,
        "= ::hglrt::given_pool(::hgl::m_hgl::m_::FEEDS_hgl());",
        2,
    );
    has(
        &unit,
        "= ::hglrt::given_pool(::hglrt::fn_make_buffer_pool(",
        4,
    );
    has(&unit, "= ::hglrt::given_pool(::std::nullopt);", 2);
    has(&unit, "static const ::hglrt::BufferPool", 0);
}

/// TIME-13, condition 2: an adaptor of HGL has its option as it is written.
/// A null stays one there, where a native adaptor is given the run's own.
#[test]
fn an_adaptor_of_hgl_keeps_the_null_of_its_option() {
    let source = format!(
        "{LINK}
adaptor direct{{pool: BufferPool? = null, n: i64 = 1}} serves heard {{ heard = n }}
adaptor whole{{pool: BufferPool, n: i64 = 1}} serves heard {{ heard = n }}
integration_test one_run {{
    bind direct at \"a\"
    bind direct{{pool: null}} at \"b\"
    bind direct{{pool: FEEDS}} at \"c\"
    bind whole{{pool: FEEDS}} at \"d\"
    bind reader at \"e\"
    bind link{{host: \"a\", pool: null}} at \"e\"
    let first = run{{length: 1ms}} all()
}}
fn all() -> i64 => heard{{path: \"a\"}}() + heard{{path: \"b\"}}() + heard{{path: \"c\"}}() + heard{{path: \"d\"}}() + heard{{path: \"e\"}}()
"
    );
    let unit = unit(&source);
    // The one of the native adaptor.
    has(&unit, "::hglrt::given_pool(", 1);
    has(&unit, "const ::hglrt::run_pools pools_;", 1);
    has(
        &unit,
        "const ::std::optional<::hglrt::BufferPool> option_",
        3,
    );
    // `compose` and its body.
    has(
        &unit,
        "[[maybe_unused]] const ::std::optional<::hglrt::BufferPool>& pool_hgl",
        2,
    );
}

/// A run whose `bind`s give no pool is written as it was.
#[test]
fn a_run_with_no_pool_opens_none() {
    let source = "module m
feed heard() -> i64
channel wire() -> i64
native adaptor link{host: str} serves wire
adaptor reader serves heard { heard = wire() }
integration_test one_run {
    bind reader
    bind link{host: \"a\"}
    let first = run{length: 1ms} listened()
}
fn listened() -> i64 => heard()
";
    has(&unit(source), "run_pools", 0);
}

/// SVC-30, TIME-13: the author's class is given the pool itself, the run's own
/// where the `bind` gives none, and the header that says so is of format 5.
#[test]
fn a_header_gives_an_adaptor_its_pool() {
    let source = format!(
        "{LINK}native adaptor plain{{pool: BufferPool}} serves wire
native const fn one() -> i64
"
    );
    let mut diagnostics = Diagnostics::new();
    let found = providers(&program(&source), &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let text = &found[0].text;
    assert_eq!(marked(text.as_bytes()), Some(5));
    has(text, "#include <hglrt/buffer_pool.h>\n", 1);
    has(
        text,
        "    struct options\n    {\n        ::hgraph::Str host_hgl;\n        \
         ::hglrt::BufferPool pool_hgl;\n    };\n",
        1,
    );
    has(
        text,
        "    struct options\n    {\n        ::hglrt::BufferPool pool_hgl;\n    };\n",
        1,
    );
    // A header of format 4 is held to it, and leaves both out.
    let run = format!(
        "{source}
integration_test one_run {{
    bind reader
    bind link{{host: \"a\"}}
    let first = run{{length: 1ms}} listened()
}}
"
    );
    let (output, said) = written(&run, Committed::Format(4));
    assert_eq!(
        said,
        [
            "the hgraph target does not write a provider of the native adaptor `link` (its header \
             has format 4, which leaves it out: `hgl prepare` writes it again) yet"
        ]
    );
    let formats = output.providers.iter();
    let formats: Vec<_> = formats
        .map(|one| marked(one.provider.text.as_bytes()))
        .collect();
    assert_eq!(formats, [Some(1)]);
}

/// A native type of core's is no parameter of a program's native function, a
/// pool no more than a clock.
#[test]
fn a_native_function_is_given_no_pool() {
    let mut diagnostics = Diagnostics::new();
    let source = "module m\nnative const fn used(pool: BufferPool) -> i64\n";
    let found = providers(&program(source), &mut diagnostics);
    assert!(found.is_empty());
    let said: Vec<_> = diagnostics
        .as_slice()
        .iter()
        .map(|one| &one.message)
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].contains("a value of `BufferPool`, a native type of another module"),
        "{said:?}"
    );
}
