//! Read rule bodies and their stated status in chapter order for the case map.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::Result;
use crate::rule_head::{canonical, rule_parts};

#[derive(Serialize)]
pub(super) struct Rule {
    source: String,
    pub status: &'static str,
    pub cases: BTreeMap<String, Vec<String>>,
}

#[derive(Default)]
pub(super) struct Rules {
    pub entries: BTreeMap<String, Rule>,
    pub order: Vec<String>,
}

// Keep ranges compact even when a chapter gives a very large upper bound.
fn statements(text: &str) -> Vec<(&str, u32, u32, &str)> {
    static STATED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"\b([A-Z]+-[0-9]+)\s+(?:is|(?:to|through)\s+",
            r"([A-Z]+-[0-9]+)[^.]{0,180}?\bare)\s+(proposed|reviewed)\b"
        ))
        .unwrap()
    });
    STATED
        .captures_iter(text)
        .filter_map(|m| {
            let (family, first) = rule_parts(m.get(1)?.as_str())?;
            let (other, last) = match m.get(2) {
                Some(id) => rule_parts(id.as_str())?,
                None => (family, first),
            };
            (family == other).then_some((family, first, last, m.get(3)?.as_str()))
        })
        .collect()
}

fn status(id: &str, body: &str, section: bool, ranges: &[(&str, u32, u32, &str)]) -> &'static str {
    static PROPOSED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\bProposed(?:\s*,[^:\n]*)?:").unwrap());
    static AGREED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bAgreed:").unwrap());
    let (family, n) = rule_parts(id).unwrap();
    let stated = |word: &str| {
        ranges
            .iter()
            .any(|&(f, a, b, s)| family == f && (a..=b).contains(&n) && word == s)
    };
    let proposal = PROPOSED.find(body);
    let whole = section || stated("proposed") || proposal.is_some_and(|m| m.start() == 0);
    if whole && !AGREED.is_match(body) {
        "proposed"
    } else if whole || proposal.is_some() {
        "mixed"
    } else if stated("reviewed") {
        "reviewed"
    } else {
        "agreed"
    }
}

impl Rules {
    pub(super) fn read(root: &Path, chapters: &[PathBuf], suites: &[String]) -> Result<Self> {
        let mut rules = Self::default();
        for dir in chapters {
            let mut files = fs::read_dir(root.join(dir))?.collect::<std::io::Result<Vec<_>>>()?;
            files.retain(|f| f.path().extension().is_some_and(|ext| ext == "md"));
            files.sort_by_key(|f| f.file_name());
            if files.is_empty() {
                return Err(format!("no chapters in {}", dir.display()).into());
            }
            for file in files {
                let source = dir
                    .join(file.file_name())
                    .to_string_lossy()
                    .replace('\\', "/");
                let text = fs::read_to_string(file.path())?.replace("\r\n", "\n");
                let ranges = statements(&text);
                let mut lines = text.lines().peekable();
                let mut section = false;
                while let Some(line) = lines.next() {
                    if line.starts_with("## ") {
                        section = line.to_ascii_lowercase().contains("proposed");
                    }
                    let Some(id) = canonical(line) else { continue };
                    let mut body = line.split_once(".** ").unwrap().1.to_owned();
                    while let Some(next) =
                        lines.next_if(|l| !l.starts_with("## ") && canonical(l).is_none())
                    {
                        body.push('\n');
                        body.push_str(next);
                    }
                    let rule = Rule {
                        source: source.clone(),
                        status: status(id, &body, section, &ranges),
                        cases: suites.iter().map(|s| (s.clone(), Vec::new())).collect(),
                    };
                    if rules.entries.insert(id.into(), rule).is_some() {
                        return Err(format!("{source}: duplicate rule {id}").into());
                    }
                    rules.order.push(id.into());
                }
            }
        }
        Ok(rules)
    }
}
