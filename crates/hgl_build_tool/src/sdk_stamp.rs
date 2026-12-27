//! One reader for the provisioner's hgl-sdk.txt, shared with the hgraph driver.
//! Keep it std-only so a standalone CMake build can run it without Cargo.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

/// Each key maps to its single nonempty value, or None for a blank or repeated field.
pub(crate) struct Stamp(BTreeMap<String, Option<String>>);

impl Stamp {
    /// Read LF-separated fields literally, allowing an unterminated last line (#1801).
    pub(crate) fn read(path: &Path) -> io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        if text.contains(['\0', '\r']) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a NUL or CR byte in hgl-sdk.txt",
            ));
        }
        let mut fields = BTreeMap::new();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            fields
                .entry(key.to_owned())
                .and_modify(|slot| *slot = None)
                .or_insert_with(|| (!value.is_empty()).then(|| value.to_owned()));
        }
        Ok(Self(fields))
    }

    /// The field's untrimmed value, if unambiguous.
    pub(crate) fn value(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_deref()
    }

    /// Require exactly one matching field, or complete absence for None.
    pub(crate) fn require(&self, key: &str, wanted: Option<&str>) -> Result<(), String> {
        match wanted {
            Some(value) if self.value(key) != Some(value) => Err(format!(
                "expected one `{key}={value}` in hgl-sdk.txt, found {}",
                self.value(key).unwrap_or("no single value").escape_debug()
            )),
            None if self.0.contains_key(key) => Err(format!("unexpected `{key}=` in hgl-sdk.txt")),
            _ => Ok(()),
        }
    }

    /// Check the supplied pins, Arrow setting and, where requested, build type (#1775).
    pub(crate) fn verify(
        &self,
        tag: &str,
        commit: &str,
        build: Option<&str>,
    ) -> Result<(), String> {
        for (key, pin) in [("tag", tag), ("commit", commit)] {
            if !pin.is_empty() {
                self.require(key, Some(pin))?;
            }
        }
        self.require("arrow", Some("off"))?;
        if let Some(build) = build {
            self.require("build-type", (build != "Release").then_some(build))?;
        }
        Ok(())
    }
}
