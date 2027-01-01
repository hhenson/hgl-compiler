//! `bytes` as the runtime library's own type (TYPE-1, #2823): a value in several blocks, made by a provider's C++, in
//! each place a program has for one, equal to the same octets in one block.

use std::path::Path;
use std::process::Command;

use super::{scratch, sdk_named, text, write};

const SOURCE: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.octets/octets.hgl");
const PROVIDER: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.octets/octets.cpp");

/// Runs `hgl` in `project`: its status, and all it says.
fn hgl(project: &Path, arguments: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(project)
        .env(super::common::PROGRESS, "off")
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.code(),
        text(&output.stdout) + &text(&output.stderr),
    )
}

/// TYPE-1, OPS-2: every case of the fixture passes.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn bytes_in_blocks_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("octets");
    write(&root, "hgl.toml", "source = ['src']\n");
    write(&root, "src/octets.hgl", SOURCE);
    let (status, said) = hgl(&root, &["prepare"]);
    assert_eq!(status, Some(0), "{said}");
    write(&root, "native/hgraph/demo/octets.cpp", PROVIDER);
    let (status, said) = hgl(&root, &["test", "--target", "hgraph"]);
    assert_eq!(status, Some(0), "{said}");
    let summary = format!(
        "{} passed, 0 failed, 0 not run",
        SOURCE.matches("\ntest ").count()
    );
    assert!(said.contains(&summary), "{summary} in {said}");
}

/// What `hgl prepare` wrote for [`EARLIER`] before `bytes` was the library's.
const EARLIER_HEADER: &str = "\
// Written by hgl prepare, format 3: the provider of module demo.earlier for hgraph. Do not edit.
#pragma once

#include <cstddef>
#include <hglrt/values.h>
#include <hgraph/types/primitive_types.h>
#include <memory>

namespace hgl_native::demo_hgl::earlier_hgl::n_
{
struct Wire_hgl
{
    /// What a value holds. The author defines it, and the functions below.
    struct data;

    static bool same(const data& lhs, const data& rhs);
    static ::std::size_t hash(const data& value);
    static ::hgraph::Str text(const data& value);
    static ::hgraph::Bytes sent_hgl(const data& value);

    ::std::shared_ptr<const data> held;

    friend bool operator==(const Wire_hgl& lhs, const Wire_hgl& rhs)
    {
        return lhs.held == rhs.held || (lhs.held && rhs.held && same(*lhs.held, *rhs.held));
    }
};

::hgl_native::demo_hgl::earlier_hgl::n_::Wire_hgl wire_hgl(::hgraph::Int n_hgl);
::hglrt::list<::hgraph::Bytes> cut_hgl(const ::hgraph::Bytes& data_hgl);
::hgraph::Int one_hgl();
}
";

/// The source an author wrote for it then.
const EARLIER_SOURCE: &str = "\
#include \"earlier.hpp\"

namespace hgl_native::demo_hgl::earlier_hgl::n_
{
struct Wire_hgl::data { ::hgraph::Bytes sent; };
bool Wire_hgl::same(const data& lhs, const data& rhs) { return lhs.sent == rhs.sent; }
::std::size_t Wire_hgl::hash(const data& value) { return value.sent.data.size(); }
::hgraph::Str Wire_hgl::text(const data& value) { return value.sent.data; }
::hgraph::Bytes Wire_hgl::sent_hgl(const data& value) { return value.sent; }
Wire_hgl wire_hgl(::hgraph::Int n)
{
    return {::std::make_shared<Wire_hgl::data>(::hgraph::Bytes{::std::string(n, 'a')})};
}
::hglrt::list<::hgraph::Bytes> cut_hgl(const ::hgraph::Bytes& data) { return {data, data}; }
::hgraph::Int one_hgl() { return 1; }
}
";

const EARLIER: &str = "module demo.earlier
native type Wire { sent: bytes }
native const fn wire(n: i64) -> Wire
native const fn cut(data: bytes) -> list<bytes>
native const fn one() -> i64
test other { assert one() == 1 }
";

/// NATIVE-7: a provider committed before `bytes` was the library's own is built
/// and run as it is, and what names `bytes` there is refused where it is used.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_earlier_provider_that_names_bytes_still_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("earlier_octets");
    write(&root, "hgl.toml", "source = ['src']\n");
    write(&root, "src/earlier.hgl", EARLIER);
    write(&root, "native/hgraph/demo/earlier.hpp", EARLIER_HEADER);
    write(&root, "native/hgraph/demo/earlier.cpp", EARLIER_SOURCE);
    let (status, said) = hgl(&root, &["test", "--target", "hgraph"]);
    assert_eq!(status, Some(0), "{said}");
    assert!(said.contains("1 passed, 0 failed, 0 not run"), "{said}");

    let used = "test uses { assert cut(convert<bytes>(\"a\")) == [] }\n\
                test held { assert wire(1) == wire(1) }\n";
    write(&root, "src/earlier.hgl", &format!("{EARLIER}{used}"));
    let (status, said) = hgl(&root, &["test", "--target", "hgraph"]);
    assert_ne!(status, Some(0), "{said}");
    for refused in ["`cut`", "`wire`"] {
        let why = format!("{refused} (its header has format 3, whose `bytes` is hgraph's");
        assert!(said.contains(&why), "{why}: {said}");
    }
    assert!(said.contains("1 passed, 0 failed, 2 not run"), "{said}");
}
