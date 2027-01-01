//! Check source lines before Markdown can hide a malformed heading (#5103).
//! The rule table separately checks visible spans, including decoded entities.

use std::collections::BTreeMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::{Result, rule_head::canonical};

// CommonMark flanking distinguishes **Note:**[ABC-1](...) from a bold link.
fn flanking(line: &str, run: Range<usize>) -> (bool, bool) {
    static PUNCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\pP\pS]").unwrap());
    let before = line[..run.start].chars().next_back();
    let after = &line[run.end..];
    let bw = before.is_none_or(char::is_whitespace);
    let aw = after.is_empty() || after.starts_with(char::is_whitespace);
    let bp = before.is_some_and(|c| PUNCT.is_match(c.encode_utf8(&mut [0; 4])));
    let ap = PUNCT.is_match(after);
    let left = !aw && (!ap || bw || bp);
    let right = !bw && (!bp || aw || ap);
    if line[run].starts_with('_') {
        (left && (!right || bp), right && (!left || ap))
    } else {
        (left, right)
    }
}

fn opens(line: &str, run: Range<usize>) -> bool {
    let (left, right) = flanking(line, run.clone());
    if !left || !right {
        return left;
    }
    // A run that can do both closes earlier runs of the same marker first.
    static TOKENS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\.|\x60+|\*{2,}|_{2,}").unwrap());
    static TICKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`+").unwrap());
    let prefix = &line[..run.start];
    let mut pos = 0;
    let mut open = 0usize;
    while let Some(token) = TOKENS.find_at(prefix, pos) {
        pos = token.end();
        if token.as_str().starts_with('`') {
            if let Some(end) = TICKS
                .find_iter(&prefix[pos..])
                .find(|m| m.len() == token.len())
            {
                pos += end.end();
            }
        } else if token.as_str().as_bytes()[0] == line.as_bytes()[run.start] {
            let (can_open, can_close) = flanking(line, token.range());
            let used = if can_close { open.min(token.len()) } else { 0 };
            open -= used;
            if can_open {
                open += token.len() - used;
            }
        }
    }
    run.len() >= open + 2
}

fn strong_count(line: &str) -> usize {
    static STRONG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:(\*{2,}|_{2,})([*_]+|[*_]*[\[`][*_\[`\s]*)?|<(?:b|strong)>[\s\[`*_]*)[A-Z][A-Z0-9]*-\d+").unwrap()
    });
    let mut pos = 0;
    let mut count = 0;
    while let Some(m) = STRONG.captures_at(line, pos) {
        if m.get(2).is_some() && !opens(line, m.get(1).unwrap().range()) {
            pos = m.get(1).unwrap().end();
        } else {
            count += 1;
            pos = m.get(0).unwrap().end();
        }
    }
    count
}

fn candidate(line: &str) -> bool {
    static ITEM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(?:[-+*]|[0-9]+[.)])\s+[*_`\s]*[A-Z][A-Z0-9]*-\d+(?:$|[^A-Za-z0-9-])")
            .unwrap()
    });
    ITEM.is_match(line)
}

#[derive(Default)]
struct Index {
    files: usize,
    heads: usize,
    locations: BTreeMap<String, Vec<String>>,
    errors: Vec<String>,
}

/// Normalize CRLF and lone CR for both raw heading and case map readers.
pub(crate) fn chapter(path: &Path) -> std::io::Result<String> {
    let text = fs::read_to_string(path)
        .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

impl Index {
    fn read(&mut self, path: &Path) -> Result<()> {
        let text = chapter(path)?;
        self.files += 1;
        for (i, line) in text.split('\n').enumerate() {
            let strong = strong_count(line);
            if strong == 0 && !candidate(line) {
                continue;
            }
            let at = format!("{}:{}", path.display(), i + 1);
            if strong == 1
                && let Some(id) = canonical(line)
            {
                self.locations.entry(id.to_owned()).or_default().push(at);
                self.heads += 1;
            } else {
                let excerpt: String = line.trim().chars().take(120).collect();
                self.errors
                    .push(format!("{at}: not the one rule-head form: {excerpt}"));
            }
        }
        Ok(())
    }

    fn walk(&mut self, dir: &Path, nested: &Path) -> Result<()> {
        let dir = chapters(dir, nested);
        if !dir.is_dir() {
            return Ok(());
        }
        let mut entries = fs::read_dir(&dir)?.collect::<std::io::Result<Vec<_>>>()?;
        if entries.is_empty() {
            return Err(format!("empty directory: {}", dir.display()).into());
        }
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                self.walk(&path, nested)?;
            } else if path.is_file() && entry.file_name().to_string_lossy().ends_with(".md") {
                self.read(&path)?;
            }
        }
        Ok(())
    }

    fn add(&mut self, path: &Path, nested: &Path) -> Result<()> {
        if path.is_file() {
            return self.read(path);
        }
        let root = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let dir = chapters(&root, nested);
        if dir.is_dir() {
            for base in [&root, &dir, dir.parent().unwrap_or(&dir)]
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
            {
                check_modules(base, &dir)?;
            }
        }
        let before = self.files;
        self.walk(path, nested)?;
        if self.files == before {
            return Err(format!("no Markdown files found in: {}", path.display()).into());
        }
        Ok(())
    }
}

fn chapters(dir: &Path, nested: &Path) -> PathBuf {
    if dir.join(".git").exists() {
        dir.join(nested)
    } else {
        dir.to_owned()
    }
}

// Missing submodules may have no directory entry at all.
fn check_modules(base: &Path, dir: &Path) -> Result<()> {
    let file = base.join(".gitmodules");
    if !file.is_file() {
        return Ok(());
    }
    let header = Regex::new(r"(?i)^\[\s*submodule(?:\s|\])").unwrap();
    let path = Regex::new(r"(?i)^path\s*=\s*(.+)$").unwrap();
    let mut active = false;
    for raw in fs::read_to_string(file)?.lines() {
        let mut line = String::new();
        let mut quoted = false;
        let mut chars = raw.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => quoted = !quoted,
                '#' | ';' if !quoted => break,
                '\\' => line.extend(chars.next()),
                ']' if !quoted && line.trim_start().starts_with('[') => {
                    line.push(c);
                    active = header.is_match(line.trim_start());
                    line.clear();
                }
                _ => line.push(c),
            }
        }
        if active && let Some(m) = path.captures(line.trim()) {
            let sub = base.join(&m[1]);
            if sub.starts_with(dir) && !sub.join(".git").exists() {
                return Err(format!("uninitialized submodule: {}", sub.display()).into());
            }
        }
    }
    Ok(())
}

/// Return 1 for invalid heads and 2 when the input set could not be read.
pub(crate) fn check(paths: &[PathBuf], nested: &Path) -> u8 {
    if !matches!(
        nested.components().next(),
        Some(std::path::Component::Normal(_))
    ) || nested.components().count() != 1
    {
        eprintln!("--nested-dir must be a single directory name");
        return 2;
    }
    let mut index = Index::default();
    for path in paths {
        if let Err(error) = index.add(path, nested) {
            eprintln!("check-rule-heads: {error}");
            return 2;
        }
    }
    for (id, places) in index.locations {
        if places.len() > 1 {
            index.errors.push(format!(
                "rule ID {id} has {} heads: {}",
                places.len(),
                places.join(", ")
            ));
        }
    }
    for error in &index.errors {
        println!("{error}");
    }
    let plural = |n| if n == 1 { "" } else { "s" };
    println!(
        "check-rule-heads: checked {} file{}, {} rule head{}",
        index.files,
        plural(index.files),
        index.heads,
        plural(index.heads)
    );
    u8::from(!index.errors.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_candidates_include_hidden_heads_but_allow_adjacent_citations() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("rules.md");
        fs::write(
            &path,
            concat!(
                "- **ABC-0001.** **Note:**[DEF-2](x)\n",
                "__Note__`ABC-1`\n",
                "~~~\n",
                "  1) `ABC-2`\n",
                "~~~\n",
                "- **ABC-4294967296.** Overflow.\n",
                "- **ABC-１.** Non-ASCII.\n",
                "- **ABC-2.** Another **ABC-3**.\n",
                "See **[ABC-4](x)**.\n",
                "<strong>ABC-5</strong>\n",
            ),
        )
        .unwrap();
        let mut index = Index::default();
        index.read(&path).unwrap();
        assert_eq!(index.heads, 1);
        assert_eq!(index.locations["ABC-0001"].len(), 1);
        assert_eq!(index.errors.len(), 6, "{:?}", index.errors);
    }

    #[test]
    fn nested_chapters_share_ids_and_missing_submodules_fail() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dirs = [root.join("chapters")];
        let nested = Path::new("chapters");
        fs::create_dir(&dirs[0]).unwrap();
        let rule = "- **ABC-1.** Text.";
        fs::write(dirs[0].join("one.md"), rule).unwrap();
        fs::write(
            root.join(".gitmodules"),
            "[submodule \"other\"] # note\npath = \"chapters/other#1\" ; note",
        )
        .unwrap();
        assert_eq!(check(&dirs, nested), 2);
        let repo = dirs[0].join("other#1");
        fs::create_dir_all(repo.join(nested)).unwrap();
        fs::write(repo.join(".git"), "").unwrap();
        fs::write(repo.join("ignored.md"), rule).unwrap();
        let second = repo.join(nested).join("two.md");
        fs::write(&second, "- **ABC-2.** Text.").unwrap();
        assert_eq!(check(&dirs, nested), 0);
        fs::write(&second, rule).unwrap();
        assert_eq!(check(&dirs, nested), 1);
    }
}
