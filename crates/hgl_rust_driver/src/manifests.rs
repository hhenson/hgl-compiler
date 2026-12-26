//! The manifests of a generated workspace.
//!
//! Those of this repository are not used: the carried crates' take fields from
//! our workspace, and the engine's names a bench. The transpiler knows which
//! crates there are and what each uses; how Cargo is told is decided here.

use std::fmt::Write as _;

use hgl_rust::runtime::{CRATES, OLDEST_RUST};
use hgl_rust::{File, Output, directory};

/// Marks a manifest owned by the generator.
pub(crate) const HEADER: &str = "# Written by the hgl compiler. Do not edit.\n";

/// Every manifest of the workspace of `output`.
pub(crate) fn of(output: &Output) -> Vec<File> {
    let generated = output.crates.iter().map(|made| {
        let uses = made.uses.iter().map(String::as_str);
        manifest(&made.name, None, uses)
    });
    let carried = CRATES
        .iter()
        .map(|made| manifest(made.name, Some(OLDEST_RUST), made.uses.iter().copied()));
    generated.chain(carried).chain([root(output)]).collect()
}

/// The workspace's own manifest.
fn root(output: &Output) -> File {
    let generated = output.crates.iter().map(|made| made.name.as_str());
    let packages = generated.chain(CRATES.iter().map(|made| made.name));
    let mut text = format!("{HEADER}\n[workspace]\nresolver = \"3\"\nmembers = [\n");
    for package in packages {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "    {},", quoted(&directory(package)));
    }
    // The carried crates are built once and called in every cycle. Generated
    // code is compiled again at each change.
    text.push_str(
        "]\n\n[profile.dev]\nopt-level = 0\npanic = \"unwind\"\ndebug = \"line-tables-only\"\n",
    );
    for made in CRATES {
        let _ = write!(
            text,
            "\n[profile.dev.package.{}]\nopt-level = 3\n",
            made.name
        );
    }
    File {
        path: "Cargo.toml".to_string(),
        text,
    }
}

/// The manifest of package `name`, which depends on the packages `uses`.
/// `oldest` is the Rust it says it needs.
fn manifest<'a>(name: &str, oldest: Option<&str>, uses: impl Iterator<Item = &'a str>) -> File {
    let place = directory(name);
    let mut text = format!(
        "{HEADER}\n[package]\nname = {}\nversion = \"0.0.0\"\nedition = \"2024\"\n",
        quoted(name)
    );
    if let Some(oldest) = oldest {
        let _ = writeln!(text, "rust-version = {}", quoted(oldest));
    }
    text.push_str("publish = false\n\n[dependencies]\n");
    let up = "../".repeat(place.split('/').count());
    for used in uses {
        let at = directory(used);
        let _ = writeln!(
            text,
            "{used} = {{ path = {} }}",
            quoted(&format!("{up}{at}"))
        );
    }
    File {
        path: format!("{place}/Cargo.toml"),
        text,
    }
}

/// `text` as a TOML string. A package's name and its directory hold no
/// character that would need an escape.
fn quoted(text: &str) -> String {
    format!("\"{text}\"")
}
