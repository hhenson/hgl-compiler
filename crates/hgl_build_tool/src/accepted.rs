//! Select documented examples and run the complete CLI check in their stated scope (#5167).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use regex::Regex;
use serde::Deserialize;

use crate::Result;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(deserialize_with = "crate::unique::read")]
    fragments: BTreeMap<String, Entry>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Entry {
    #[serde(deserialize_with = "scope")]
    scope: Option<Scope>,
    unsupported: Option<String>,
    diagnostics: Vec<Expected>,
    supported_excludes: Vec<usize>,
}

// Missing scope uses the default wrapper. An explicit null is not a scope.
fn scope<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Scope>, D::Error> {
    Scope::deserialize(d).map(Some)
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Scope {
    prefix: Vec<String>,
    suffix: Vec<String>,
    body: Body,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Body {
    #[default]
    Declarations,
    Expressions,
    Statements,
}

#[derive(Deserialize, Debug, PartialEq, Eq, Ord, PartialOrd)]
#[serde(deny_unknown_fields)]
struct Expected {
    code: String,
    line: usize,
}

impl Manifest {
    fn read(path: &Path) -> Result<Self> {
        let bytes = fs::read(path)?;
        // Decode from the original bytes so duplicate keys cannot disappear.
        let mut manifest: Self = serde_json::from_slice(&bytes)?;
        // Serde also accepts positional arrays for structs. The manifest
        // requires JSON objects at every level where a struct is expected.
        let document: serde_json::Value = serde_json::from_slice(&bytes)?;
        if !document.is_object() {
            return Err("expected a manifest object".into());
        }
        let key = Regex::new(r"^[^#]+/[^#]+\.md#[1-9][0-9]*$")?;
        let code = Regex::new(r"^[a-z][a-z0-9_.]*$")?;
        for (name, entry) in &mut manifest.fragments {
            let excludes = &entry.supported_excludes;
            let raw = &document["fragments"][name.as_str()];
            if !raw.is_object()
                || raw.get("scope").is_some_and(|s| !s.is_object())
                || raw["diagnostics"]
                    .as_array()
                    .is_some_and(|ds| ds.iter().any(|d| !d.is_object()))
                || !key.is_match(name)
                || entry
                    .unsupported
                    .as_ref()
                    .is_some_and(|s| s.trim().is_empty())
                || entry.unsupported.is_some() == entry.diagnostics.is_empty()
                || (!excludes.is_empty() && entry.unsupported.is_none())
                || excludes.contains(&0)
                || excludes.iter().collect::<BTreeSet<_>>().len() != excludes.len()
                || entry
                    .diagnostics
                    .iter()
                    .any(|d| d.line == 0 || !code.is_match(&d.code))
            {
                return Err(format!("invalid manifest entry {name}").into());
            }
            // Compare multisets: more than one error can have the same code and line.
            entry.diagnostics.sort();
        }
        Ok(manifest)
    }
}

struct Fragment {
    page: String,
    opening: usize,
    body: Vec<String>,
    module: bool,
    entry: Entry,
}

// Read raw delimiters because a Markdown parser can hide a malformed opening.
struct Labels {
    fence: Regex,
    heading: Regex,
    title: Regex,
    accepted: Regex,
    claim: Regex,
    module: Regex,
    rejection: Regex,
}

impl Labels {
    fn new() -> Result<Self> {
        Ok(Self {
            fence: Regex::new(
                r"(?i)^\s*(?:(?:>|[-*+]\s|[0-9]+[.)]\s)\s*)*(`{3,}|~{3,})\s*\{?\.?hgl(?:[^\w-]|$)",
            )?,
            heading: Regex::new(r"^\s*#{1,6}\s+")?,
            title: Regex::new(r"^#{1,6}\s+Accepted illustration$")?,
            accepted: Regex::new(concat!(
                r"^Accepted (?:illustration(?:\s*[:,;]| of\b)|fragments?\s*[:,;]",
                r"|expression fragments(?:\s*[:,;]| for [A-Z]+-[0-9]+,)",
                r"|value-function fragments?(?:\s*[:,;]| using\b))"
            ))?,
            claim: Regex::new(r"^[\s#>*_+-]*(?:[0-9]+[.)][\s*_]*)?Accepted\b")?,
            module: Regex::new(r"^module\b")?,
            rejection: Regex::new(r"^\s*#\s*expect-error\b")?,
        })
    }

    fn accepted(&self, before: &[&str]) -> Result<bool> {
        let Some(last) = before.iter().rposition(|s| !s.trim().is_empty()) else {
            return Ok(false);
        };
        let start = before[..last]
            .iter()
            .rposition(|s| s.trim().is_empty())
            .map_or(0, |i| i + 1);
        let paragraph = &before[start..=last];
        let label = match paragraph.iter().rposition(|s| self.heading.is_match(s)) {
            Some(i) if start + i == last && self.title.is_match(before[last].trim()) => {
                return Ok(true);
            }
            Some(i) => before[(start + i + 1).min(last)],
            None if self.accepted.is_match(paragraph.join("\n").trim()) => return Ok(true),
            None => paragraph[0],
        };
        if self.claim.is_match(label) {
            return Err("unrecognized Accepted label".into());
        }
        Ok(false)
    }

    fn collect(
        &self,
        page: &str,
        text: &str,
        manifest: &mut Manifest,
        out: &mut Vec<Fragment>,
    ) -> Result<()> {
        let lines: Vec<_> = text.lines().collect();
        let mut ordinal = 0;
        let mut index = 0;
        while index < lines.len() {
            let line = lines[index];
            let opening = index + 1;
            let at = format!("{page}:{opening}");
            index += 1;
            if line.trim() != "```hgl" {
                if let Some(c) = self.fence.captures(line)
                    && !(c[1].starts_with('`') && line[c.get(1).unwrap().end()..].contains('`'))
                {
                    return Err(format!("{at}: open HGL fences with ```hgl alone").into());
                }
                continue;
            }
            let indent = &line[..line.len() - line.trim_start().len()];
            let mut body = Vec::new();
            loop {
                let next = *lines
                    .get(index)
                    .ok_or_else(|| format!("{at}: unclosed HGL fence"))?;
                index += 1;
                let stripped = next.strip_prefix(indent);
                if stripped.is_some_and(|s| s.trim() == "```") {
                    break;
                }
                body.push(stripped.unwrap_or(next).to_owned());
            }
            if body.is_empty() {
                body.push(String::new());
            }
            let accepted = self
                .accepted(&lines[..opening - 1])
                .map_err(|e| format!("{at}: {e}"))?;
            let complete = body.first().is_some_and(|s| self.module.is_match(s))
                && !body.iter().any(|s| self.rejection.is_match(s));
            if accepted || complete {
                ordinal += 1;
                let entry = manifest
                    .fragments
                    .remove(&format!("{page}#{ordinal}"))
                    .unwrap_or_default();
                let module = self.module.is_match(body.join("\n").trim_start());
                out.push(Fragment {
                    page: page.into(),
                    opening,
                    body,
                    module,
                    entry,
                });
            }
        }
        Ok(())
    }
}

impl Fragment {
    // Index by zero-based CLI line. Only original lines can satisfy an expectation.
    fn render(&self, excludes: &[usize]) -> (String, BTreeMap<usize, usize>) {
        let mut lines = Vec::new();
        let mut original = BTreeMap::new();
        let default = Scope::default();
        let scope = if self.module && excludes.is_empty() {
            &default
        } else {
            self.entry.scope.as_ref().unwrap_or(&default)
        };
        if !self.module {
            let stem = Path::new(&self.page)
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .replace(|c: char| !c.is_ascii_alphanumeric(), "_");
            lines.push(format!("module accepted_spec.{stem}_{}", self.opening));
            lines.push(String::new());
        }
        lines.extend_from_slice(&scope.prefix);
        for (offset, source) in self.body.iter().enumerate() {
            let number = offset + 1;
            if excludes.contains(&number) {
                continue;
            }
            original.insert(lines.len(), number);
            lines.push(match scope.body {
                Body::Expressions if source.trim().is_empty() => source.clone(),
                Body::Expressions if !source.trim_start().starts_with('#') => {
                    format!("    let accepted_expression_{number} = {source}")
                }
                Body::Expressions | Body::Statements if !source.is_empty() => {
                    format!("    {source}")
                }
                _ => source.clone(),
            });
        }
        lines.extend_from_slice(&scope.suffix);
        (lines.join("\n") + "\n", original)
    }

    fn compile(&self, hgl: &Path, core: &Path, excludes: &[usize]) -> Result<bool> {
        let dir = tempfile::tempdir()?;
        let directory = dir.path().canonicalize()?;
        let path = directory
            .join(Path::new(&self.page).file_name().unwrap())
            .with_extension("hgl");
        let (source, original) = self.render(excludes);
        fs::write(&path, source)?;
        let output = Command::new(hgl)
            .args(["check", "--json"])
            .arg(core)
            .arg(directory)
            .output()?;
        let at = format!("{}:{}", self.page, self.opening);
        if !matches!(output.status.code(), Some(0 | 1)) {
            return Err(format!(
                "{at}: hgl check {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        let report: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        let errors = report["diagnostics"]
            .as_array()
            .ok_or("missing diagnostics")?;
        let unsupported = excludes.is_empty() && self.entry.unsupported.is_some();
        if output.status.success() {
            if unsupported {
                eprintln!("{at}: stale unsupported entry");
            }
            return Ok(!unsupported);
        }
        let mut actual = Vec::new();
        let mut details = Vec::new();
        for error in errors.iter().filter(|e| e["severity"] == "error") {
            let primary = &error["primary"];
            let file = primary["file"].as_str().ok_or("missing diagnostic path")?;
            let line = primary["start"]["line"]
                .as_u64()
                .ok_or("missing diagnostic line")? as usize;
            let code = error["code"].as_str().ok_or("missing diagnostic code")?;
            let mapped = original.get(&line).filter(|_| Path::new(file) == path);
            let location = match mapped {
                Some(n) => format!("{}:{}", self.page, self.opening + n),
                None => format!("{file}:{}", line + 1),
            };
            details.push(format!("{location}: {code}: {}", error["message"]));
            actual.push(Expected {
                code: code.into(),
                line: mapped.copied().unwrap_or(0),
            });
        }
        actual.sort();
        if unsupported && actual == self.entry.diagnostics {
            return Ok(true);
        }
        if unsupported {
            eprintln!(
                "{at}: expected fragment diagnostics {:?}",
                self.entry.diagnostics
            );
        } else if !excludes.is_empty() {
            eprintln!("{at}: supported portion rejected");
        } else {
            eprintln!("{at}: accepted fragment rejected");
        }
        eprintln!("{}", details.join("\n"));
        Ok(false)
    }
}

fn run(chapters: &Path, manifest: &Path, core: &Path, hgl: &Path) -> Result<u8> {
    let mut manifest = Manifest::read(manifest)?;
    let labels = Labels::new()?;
    let mut fragments = Vec::new();
    let mut pages = fs::read_dir(chapters)?
        .map(|e| e.map(|p| p.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    pages.sort();
    let base = chapters
        .file_name()
        .ok_or("expected a named chapter directory")?
        .to_string_lossy();
    for path in pages
        .iter()
        .filter(|p| p.extension().is_some_and(|s| s == "md"))
    {
        let page = format!("{base}/{}", path.file_name().unwrap().to_string_lossy());
        labels.collect(
            &page,
            &crate::rule_heads::chapter(path)?,
            &mut manifest,
            &mut fragments,
        )?;
    }
    if let Some(key) = manifest.fragments.keys().next() {
        eprintln!("{key}: no accepted fragment");
        return Ok(1);
    }
    if fragments.is_empty() {
        eprintln!("no accepted HGL fragments found");
        return Ok(1);
    }
    for f in &fragments {
        let lines = f
            .entry
            .diagnostics
            .iter()
            .map(|d| d.line)
            .chain(f.entry.supported_excludes.iter().copied());
        for line in lines {
            if line > f.body.len() {
                eprintln!("{}:{}: line {line} outside fragment", f.page, f.opening);
                return Ok(1);
            }
        }
    }
    let (mut passed, mut scoped, mut unsupported, mut failed) = (0, 0, 0, 0);
    for f in fragments {
        let excludes = &f.entry.supported_excludes;
        if !f.compile(hgl, core, &[])?
            || (!excludes.is_empty() && !f.compile(hgl, core, excludes)?)
        {
            failed += 1;
        } else if f.entry.unsupported.is_some() {
            unsupported += 1;
        } else if f.entry.scope.is_some() {
            scoped += 1;
        } else {
            passed += 1;
        }
    }
    println!(
        "accepted spec fragments: {passed} passed, {scoped} passed with scope, {unsupported} known unsupported, {failed} failed"
    );
    Ok(u8::from(failed != 0))
}

/// Exit 1 for a failed example or stale manifest, 2 for unreadable input.
pub(crate) fn check(chapters: &Path, manifest: &Path, core: &Path, hgl: &Path) -> u8 {
    run(chapters, manifest, core, hgl).unwrap_or_else(|error| {
        eprintln!("check-spec-accepted: {error}");
        2
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, json: &str) -> Result<Vec<Fragment>> {
        let file = tempfile::NamedTempFile::new()?;
        fs::write(file.path(), json)?;
        let mut manifest = Manifest::read(file.path())?;
        let mut fragments = Vec::new();
        Labels::new()?.collect("pages/p.md", text, &mut manifest, &mut fragments)?;
        Ok(fragments)
    }

    #[test]
    fn selection_counts_only_accepted_fences_and_unmarked_modules() {
        let pages = "```hgl\nignored\n```\n\n```hgl\nmodule bad\n # expect-error(x)\n```\n\n\
                     ```hgl\nmodule good\n```\n\n## Accepted illustration\n\n  ```hgl\n  yes\n  ```";
        let found = read(pages, r#"{"fragments":{"pages/p.md#2":{"scope":{}}}}"#).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].render(&[]).0, "module good\n");
        assert_eq!(found[1].body, ["yes"]);
        assert!(found[1].entry.scope.is_some());
    }

    #[test]
    fn expression_scope_maps_comments_and_keeps_original_numbers_after_exclusion() {
        let found = read(
            "Accepted expression fragments:\n\n```hgl\n# note\nbad\n42\n```",
            r#"{"fragments":{"pages/p.md#1":{
                "scope":{"body":"expressions","prefix":["begin"],"suffix":["end"]},
                "unsupported":"pending","supported_excludes":[2],
                "diagnostics":[{"code":"x","line":2},{"code":"x","line":2}]
            }}}"#,
        )
        .unwrap();
        let f = &found[0];
        assert_eq!(f.entry.diagnostics.len(), 2);
        assert_eq!(f.render(&[]).1[&4], 2);
        let (text, map) = f.render(&f.entry.supported_excludes);
        assert_eq!(
            text,
            "module accepted_spec.p_3\n\nbegin\n    # note\n    let accepted_expression_3 = 42\nend\n"
        );
        assert_eq!(map, BTreeMap::from([(3, 1), (4, 3)]));
    }

    #[test]
    fn manifest_objects_cannot_be_positional_arrays() {
        for json in [
            r#"[{"pages/p.md#1":{}}]"#,
            r#"{"fragments":{"pages/p.md#1":[]}}"#,
            r#"{"fragments":{"pages/p.md#1":{"scope":[]}}}"#,
            r#"{"fragments":{"pages/p.md#1":{"unsupported":"pending","diagnostics":[["x",1]]}}}"#,
        ] {
            assert!(read("```hgl\nmodule good\n```", json).is_err(), "{json}");
        }
    }

    #[test]
    fn malformed_examples_and_duplicate_keys_cannot_disappear() {
        for page in [
            "~~~hgl",
            "> ```hgl",
            "```hgl title",
            "```hgl",
            "**Accepted:**\n\n```hgl\nx\n```",
        ] {
            assert!(read(page, r#"{"fragments":{}}"#).is_err(), "{page}");
        }
        for json in [
            r#"{"fragments":{"pages/p.md#1":{},"pages/p.md#1":{}}}"#,
            r#"{"fragments":{"pages/p.md#1":{"scope":{},"scope":{}}}}"#,
            r#"{"fragments":{"pages/p.md#1":{"unsupported":"pending"}}}"#,
        ] {
            assert!(read("", json).is_err(), "{json}");
        }
    }
}
