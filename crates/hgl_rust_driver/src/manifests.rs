//! The manifests of a generated workspace.
//!
//! Those of this repository are not used: the carried crates' take fields from
//! our workspace, and the engine's names a bench. The transpiler knows which
//! crates there are and what each uses; how Cargo is told is decided here.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use hgl_rust::runtime::{CRATES, OLDEST_RUST};
use hgl_rust::{File, Output, directory};

use crate::profile::{CARRIED_LEVEL, Profile, SETTINGS};

/// Marks a manifest owned by the generator.
pub(crate) const HEADER: &str = "# Written by the hgl compiler. Do not edit.\n";

/// Every manifest of the workspace of `output`.
pub(crate) fn of(output: &Output, sources: &BTreeMap<&str, &str>, profile: Profile) -> Vec<File> {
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
        .chain([root(output, profile)])
        .collect()
}

/// The file that holds Cargo to `profile` in each package of `output`'s
/// workspace, whatever the user's own configuration says.
pub(crate) fn settings(output: &Output, profile: Profile) -> File {
    let generated = output.crates.iter().map(|made| made.name.as_str());
    let generated = generated.map(|name| (name, profile.opt_level));
    let carried = CRATES.iter().map(|made| (made.name, CARRIED_LEVEL));
    File {
        path: SETTINGS.to_string(),
        text: profile.enforced(generated.chain(carried)),
    }
}

/// The workspace's own manifest.
fn root(output: &Output, profile: Profile) -> File {
    let generated = output.crates.iter().map(|made| made.name.as_str());
    let packages = generated.chain(CRATES.iter().map(|made| made.name));
    let mut text = format!("{HEADER}\n[workspace]\nresolver = \"3\"\nmembers = [\n");
    for package in packages {
        // Writing to a `String` cannot fail.
        let _ = writeln!(text, "    {},", quoted(&directory(package)));
    }
    text.push_str("]\n");
    profile.write(&mut text);
    // The carried crates are built once and called in every cycle. Generated
    // code is compiled again at each change. A level of their own lets Cargo
    // keep them from one `dev` level to the other. A release build has one
    // level for all.
    if profile.opt_level < CARRIED_LEVEL {
        for made in CRATES {
            let _ = write!(
                text,
                "\n[profile.{}.package.{}]\nopt-level = {CARRIED_LEVEL}\n",
                profile.name, made.name
            );
        }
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
