#![forbid(unsafe_code)]
//! The program's tests. Written by the hgl compiler. Do not edit.

use hgl_test_host::Test;

fn main() -> std::process::ExitCode {
    hgl_test_host::main(&[
        Test {
            name: "bench.scalar::chain_10",
            body: ::bench_scalar::tests::chain_10,
        },
        Test {
            name: "bench.scalar::chain_out_10",
            body: ::bench_scalar::tests::chain_out_10,
        },
    ])
}
