//! The manifests of a generated workspace.
//!
//! Those of this repository are not used: the carried crates' take fields from
//! our workspace, and the engine's names a bench. The transpiler knows which
//! crates there are and what each uses; how Cargo is told is decided here.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use hgl_driver::target::Optimisation;
use hgl_rust::runtime::{CRATES, OLDEST_RUST};
use hgl_rust::{File, Output, directory};

/// Marks a manifest owned by the generator.
pub(crate) const HEADER: &str = "# Written by the hgl compiler. Do not edit.\n";

/// Every manifest of the workspace of `output`.
pub(crate) fn of(
    output: &Output,
    sources: &BTreeMap<&str, &str>,
    optimisation: Optimisation,
) -> Vec<File> {
    let generated = output.crates.iter().map(|made| {
        let uses = made.uses.iter().map(String::as_str);
        manifest(&made.name, None, uses, sources)
    });
    let carried = CRATES.iter().map(|made| {
        let mut file = manifest(
            made.name,
            Some(OLDEST_RUST),
            made.uses.iter().copied(),
            sources,
        );
        // Cargo checks cfg(feature = ...) even for switches left off (#3580).
        if !made.features.is_empty() {
            file.text.push_str("\n[features]\n");
            for feature in made.features {
                let _ = writeln!(file.text, "{} = []", quoted(feature));
            }
        }
        file
    });
    generated
        .chain(carried)
        .chain([root(output, optimisation)])
        .collect()
}

/// The workspace's own manifest.
fn root(output: &Output, optimisation: Optimisation) -> File {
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
    // Package profiles let Cargo retain the carried crates across level
    // changes and distinguish generated artifacts by their compiler settings.
    let level = match optimisation {
        Optimisation::None => 0,
        Optimisation::Normal => 2,
        Optimisation::Full => 3,
    };
    if level != 0 {
        for made in &output.crates {
            let _ = write!(
                text,
                "\n[profile.dev.package.{}]\nopt-level = {level}\n",
                made.name
            );
        }
    }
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
fn manifest<'a>(
    name: &str,
    oldest: Option<&str>,
    uses: impl Iterator<Item = &'a str>,
    sources: &BTreeMap<&str, &str>,
) -> File {
    let place = directory(name);
    let digest = source_digest(&place, sources);
    let mut text = format!(
        "{HEADER}\n[package]\nname = {}\nversion = \"0.0.0+{digest}\"\nedition = \"2024\"\n",
        quoted(name)
    );
    if let Some(oldest) = oldest {
        let _ = writeln!(text, "rust-version = {}", quoted(oldest));
    }
    text.push_str("publish = false\n\n[dependencies]\n");
    let up = vec![".."; place.split('/').count()].join("/");
    for used in uses {
        let at = directory(used);
        let _ = writeln!(
            text,
            "{used} = {{ path = {} }}",
            quoted(&format!("{up}/{at}"))
        );
    }
    File {
        path: format!("{place}/Cargo.toml"),
        text,
    }
}

/// #3439: make the sources part of Cargo's package identity. A different
/// version invalidates this crate and its dependents even if no file is newer
/// than the last build. Use the intended bytes, including on a no-write retry.
fn source_digest(place: &str, sources: &BTreeMap<&str, &str>) -> blake3::Hash {
    let prefix = format!("{place}/");
    let mut hash = blake3::Hasher::new();
    // The sorted range visits just this package, in a stable order.
    for (&path, &text) in sources.range(prefix.as_str()..) {
        if !path.starts_with(&prefix) {
            break;
        }
        for field in [path, text] {
            hash.update(&(field.len() as u64).to_le_bytes());
            hash.update(field.as_bytes());
        }
    }
    hash.finalize()
}

/// `text` as a TOML string. A package's name and its directory hold no
/// character that would need an escape.
fn quoted(text: &str) -> String {
    format!("\"{text}\"")
}
