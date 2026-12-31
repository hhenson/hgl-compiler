//! Measure gate key overlap (#4905). Logs contain digests only and never
//! provide inputs to compilation or authorize a cross-run object hit.

use std::collections::BTreeMap;
use std::env;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;

use blake3::Hasher;
use serde::{Deserialize, Serialize};

use crate::Result;

const PARTS: [&str; 7] = [
    "step-root",
    "paths",
    "flags",
    "environment",
    "headers",
    "pch",
    "compiler",
];
const SURVEY: &str = "survey";
const REQUESTS: &str = "requests";
const ROW: &str = "SDK object v1 ";
const END: &str = "SDK objects v1 ";

/// The full key decides equality. Short component digests only explain misses.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct Key {
    id: String,
    generated: String,
    parts: [String; 7],
}

impl Key {
    /// Combine fixed-width digests in the order of PARTS.
    pub(super) fn new(text: Hasher, inputs: [Hasher; 6], compiler: &[u8]) -> Self {
        let generated = text.finalize();
        let [step, paths, flags, environment, headers, pch] = inputs.map(|hash| hash.finalize());
        let parts = [
            step,
            paths,
            flags,
            environment,
            headers,
            pch,
            blake3::hash(compiler),
        ];
        let mut hash = Hasher::new();
        hash.update(generated.as_bytes());
        for part in &parts {
            hash.update(part.as_bytes());
        }
        Self {
            id: hash.finalize().to_hex().to_string(),
            generated: generated.to_hex().to_string(),
            parts: parts.map(|part| part.to_hex()[..24].to_owned()),
        }
    }

    /// The run-local object directory name.
    pub(super) fn id(&self) -> &str {
        &self.id
    }

    fn differences(&self, other: &Self) -> Vec<&'static str> {
        PARTS
            .into_iter()
            .enumerate()
            .filter_map(|(i, name)| (self.parts[i] != other.parts[i]).then_some(name))
            .collect()
    }
}

/// Only the two separate landing gates create a survey directory.
pub(in crate::packed) fn start(store: &Path) -> io::Result<()> {
    let survey = store.join(SURVEY);
    std::fs::create_dir(&survey)?;
    File::create_new(survey.join(REQUESTS))?;
    Ok(())
}

/// One entry per launcher call, including bypasses and run-local hits.
pub(super) fn record(store: &Path, key: Option<&Key>) -> io::Result<()> {
    let survey = store.join(SURVEY);
    if !survey.try_exists()? {
        return Ok(());
    }
    let mut file = File::options().append(true).open(survey.join(REQUESTS))?;
    file.lock()?;
    writeln!(file, "{}", serde_json::to_string(&key)?)
}

/// Tester prefixes and replayed child output can contain arbitrary bytes.
fn payload<'a>(line: &'a [u8], marker: &str) -> Option<&'a [u8]> {
    let at = line
        .windows(marker.len())
        .position(|part| part == marker.as_bytes())?;
    Some(&line[at + marker.len()..])
}

#[derive(Default)]
struct Survey {
    counts: BTreeMap<Key, usize>,
    bypass: usize,
}

impl Survey {
    fn requests(&self) -> usize {
        self.bypass + self.counts.values().sum::<usize>()
    }

    fn emit(&self, mut out: impl Write) -> Result<()> {
        for (key, count) in &self.counts {
            writeln!(out, "{ROW}{}", serde_json::to_string(&(key, count))?)?;
        }
        writeln!(
            out,
            "{END}requests={} distinct={} bypass={}",
            self.requests(),
            self.counts.len(),
            self.bypass
        )?;
        Ok(())
    }

    fn read(log: impl BufRead) -> Result<Self> {
        let mut survey = Self::default();
        let mut summary = None;
        for line in log.split(b'\n') {
            let line = line?;
            let line = line.strip_suffix(b"\r").unwrap_or(&line);
            if let Some(row) = payload(line, ROW) {
                let (key, count) = serde_json::from_slice(row)?;
                if count == 0 || survey.counts.insert(key, count).is_some() {
                    return Err("invalid or duplicate SDK object row".into());
                }
            } else if let Some(end) = payload(line, END)
                && summary
                    .replace(std::str::from_utf8(end)?.to_owned())
                    .is_some()
            {
                return Err("expected a single SDK gate log".into());
            }
        }
        let summary = summary.ok_or("missing SDK object summary")?;
        let (_, bypass) = summary
            .rsplit_once(" bypass=")
            .ok_or("missing bypass count")?;
        survey.bypass = bypass.parse()?;
        if summary
            != format!(
                "requests={} distinct={} bypass={}",
                survey.requests(),
                survey.counts.len(),
                survey.bypass
            )
        {
            return Err("incomplete SDK object log".into());
        }
        Ok(survey)
    }

    fn previous(path: &Path, other_gate: Option<&Path>) -> Result<Self> {
        let mut previous = Self::read(BufReader::new(File::open(path)?))?;
        if let Some(other) = other_gate {
            let mut second = Self::read(BufReader::new(File::open(other)?))?;
            // Only membership matters. A key in both gates matches once.
            previous.counts.append(&mut second.counts);
        }
        Ok(previous)
    }

    fn compare(&self, previous: &Self, mut out: impl Write) -> io::Result<()> {
        let mut by_text = BTreeMap::new();
        for key in previous.counts.keys() {
            by_text
                .entry(&key.generated)
                .or_insert_with(Vec::new)
                .push(key);
        }
        let mut matched = 0usize;
        let mut distinct = 0usize;
        let mut changed = 0usize;
        let mut reasons = BTreeMap::new();
        for (key, count) in &self.counts {
            let Some(candidates) = by_text.get(&key.generated) else {
                changed += count;
                continue;
            };
            if candidates.iter().any(|prior| prior.id == key.id) {
                matched += count;
                distinct += 1;
            } else if let Some(parts) = candidates
                .iter()
                .map(|prior| key.differences(prior))
                .min_by_key(Vec::len)
            {
                *reasons.entry(parts.join("+")).or_insert(0usize) += count;
            }
        }
        writeln!(
            out,
            "SDK previous objects: matched={matched}/{} distinct={distinct}/{} new-text={changed} bypass={}",
            self.requests(),
            self.counts.len(),
            self.bypass
        )?;
        for (parts, count) in reasons {
            writeln!(out, "SDK equal generated text: {parts} changed={count}")?;
        }
        Ok(())
    }
}

/// Print the survey before the private store disappears.
pub(in crate::packed) fn report(store: &Path, mut out: impl Write) -> Result<()> {
    let previous = env::var_os("HGL_PACKED_PREVIOUS_LOG");
    let other = env::var_os("HGL_PACKED_OTHER_GATE_LOG");
    let survey = collect(store)?;
    survey.emit(&mut out)?;
    if let Some(path) = previous {
        let prior = Survey::previous(Path::new(&path), other.as_deref().map(Path::new))?;
        survey.compare(&prior, out)?;
    }
    Ok(())
}

fn collect(store: &Path) -> Result<Survey> {
    let mut survey = Survey::default();
    for line in BufReader::new(File::open(store.join(SURVEY).join(REQUESTS))?).lines() {
        match serde_json::from_str::<Option<Key>>(&line?)? {
            Some(key) => *survey.counts.entry(key).or_default() += 1,
            None => survey.bypass += 1,
        }
    }
    Ok(survey)
}

/// Compare a gate log with the preceding group without rebuilding either.
pub(crate) fn compare_logs(
    previous: &Path,
    current: &Path,
    other_gate: Option<&Path>,
) -> Result<()> {
    let prior = Survey::previous(previous, other_gate)?;
    Survey::read(BufReader::new(File::open(current)?))?.compare(&prior, io::stdout().lock())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::fs;

    #[test]
    fn recording_errors_propagate_only_for_enabled_surveys() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = dir.path();
        record(store, None)?;
        start(store)?;
        let requests = store.join(SURVEY).join(REQUESTS);
        fs::remove_file(&requests)?;
        assert!(record(store, None).is_err());
        fs::create_dir(requests)?;
        assert!(record(store, None).is_err());
        Ok(())
    }

    #[test]
    fn gate_keys_and_repeated_requests() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = dir.path();
        let compiler = store.join("cxx");
        let source = store.join("unit.cpp");
        let header = store.join("type-one.h");
        let forced = store.join("forced.h");
        fs::write(&compiler, "compiler")?;
        fs::write(&source, "#include \"type-one.h\"\n")?;
        fs::write(&header, "one")?;
        fs::write(&forced, "forced")?;
        let key = |flag: &str| {
            let args = [
                compiler.clone().into_os_string(),
                OsString::from(flag),
                "-include".into(),
                forced.clone().into_os_string(),
            ];
            super::super::key(store, &args, &source).unwrap().unwrap()
        };
        let original = key("-O1");
        let flags = key("-O2");
        assert_ne!(original.id(), flags.id());
        assert_eq!(original.differences(&flags), ["flags"]);
        fs::write(&header, "two")?;
        let headers = key("-O1");
        assert_ne!(original.id(), headers.id());
        assert_eq!(original.differences(&headers), ["headers"]);
        fs::write(&header, "one")?;
        fs::write(&compiler, "new compiler")?;
        let changed = key("-O1");
        assert_ne!(original.id(), changed.id());
        assert_eq!(original.differences(&changed), ["compiler"]);
        fs::write(&source, "other")?;
        let text = key("-O1");
        assert_ne!(changed.id(), text.id());
        assert_ne!(changed.generated, text.generated);
        fs::write(store.join("forced.h.gch"), "pch")?;
        assert_eq!(text.differences(&key("-O1")), ["pch"]);

        let previous = Survey {
            counts: BTreeMap::from([(original.clone(), 1)]),
            bypass: 0,
        };
        start(store)?;
        for request in [
            Some(&original),
            Some(&original),
            Some(&flags),
            Some(&text),
            None,
        ] {
            record(store, request)?;
        }
        let mut log = Vec::new();
        collect(store)?.emit(&mut log)?;
        let mut replay = b"diagnostic \xff\n\xfe ".to_vec();
        replay.extend_from_slice(&log);
        let current = Survey::read(replay.as_slice())?;
        let mut output = Vec::new();
        current.compare(&previous, &mut output)?;
        let output = String::from_utf8(output)?;
        assert!(output.contains("matched=2/5 distinct=1/3 new-text=1 bypass=1"));
        assert!(output.contains("flags changed=1"));
        let first = store.join("core");
        let second = store.join("sdk");
        previous.emit(File::create(&first)?)?;
        Survey {
            counts: BTreeMap::from([(original, 3), (flags, 2)]),
            bypass: 0,
        }
        .emit(File::create(&second)?)?;
        let both = Survey::previous(&first, Some(&second))?;
        let mut output = Vec::new();
        current.compare(&both, &mut output)?;
        assert!(
            String::from_utf8(output)?.contains("matched=3/5 distinct=2/3 new-text=1 bypass=1")
        );

        let missing_first = &log[log.iter().position(|byte| *byte == b'\n').unwrap() + 1..];
        assert!(Survey::read(missing_first).is_err());
        Ok(())
    }
}
