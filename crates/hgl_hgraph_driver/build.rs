//! Gives the CLI the same hgraph tag, and the commit it is locked to, as SDK
//! provisioning and packaging.

fn main() {
    for (file, variable) in [
        ("../../HGRAPH_TAG", "HGL_HGRAPH_TAG"),
        ("../../HGRAPH_COMMIT", "HGL_HGRAPH_COMMIT"),
    ] {
        println!("cargo:rerun-if-changed={file}");
        let value = std::fs::read_to_string(file).expect("the workspace pins hgraph");
        println!("cargo:rustc-env={variable}={}", value.trim());
    }
}
