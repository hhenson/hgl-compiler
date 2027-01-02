//! The tester's packed-program protocol (#4009). Only a complete first
//! report permits a retry. Keep each child's transcript and result together.

use std::collections::HashSet;
use std::env;
use std::fs::File;
use std::io::{self, BufRead, Write};
use std::process::Command;

use crate::Result;

/// The request for this step. Ordinary Cargo commands do not use the protocol.
#[derive(Default)]
pub(crate) struct Report {
    /// Whether the tester requested program records for this step.
    pub(super) enabled: bool,
    retry: Option<String>,
}

impl Report {
    /// Read the tester's opt-in and optional retry selection.
    pub(crate) fn from_env() -> Result<Self> {
        let enabled = env::var_os("HGL_AI_RETRY_PROGRAMS").as_deref() == Some("1".as_ref());
        let retry = match env::var("HGL_AI_RETRY_PROGRAM_IDS") {
            Ok(ids) if enabled => Some(ids),
            Err(env::VarError::NotUnicode(_)) if enabled => return Err("invalid retry IDs".into()),
            _ => None,
        };
        Ok(Self { enabled, retry })
    }

    /// A retry can omit jobs even when all selected programs pass.
    pub(crate) fn is_retry(&self) -> bool {
        self.retry.is_some()
    }

    /// Child tests may themselves launch a packed runner. Keep this step's
    /// selection private and save both streams in a single transcript.
    pub(crate) fn capture(command: &mut Command) -> io::Result<File> {
        let log = tempfile::tempfile()?;
        command
            .env_remove("HGL_AI_RETRY_PROGRAMS")
            .env_remove("HGL_AI_RETRY_PROGRAM_IDS")
            .stdout(log.try_clone()?)
            .stderr(log.try_clone()?);
        Ok(log)
    }

    /// Start all lanes on the first run. A retry runs serially in plan
    /// order, so a second failure cannot leave another lane running.
    pub(crate) fn run<T: Copy>(
        &self,
        mut out: impl Write,
        programs: &[T],
        name: impl Fn(T) -> String,
        first: impl FnOnce() -> Result<u8>,
        one: impl Fn(T) -> Result<u8>,
    ) -> Result<u8> {
        if !self.enabled {
            return first();
        }
        let mut selected = Vec::new();
        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        let mut requested = match &self.retry {
            Some(json) if json.len() > 8192 => return Err("retry selection too long".into()),
            Some(json) => {
                let names: Vec<String> = serde_json::from_str(json)?;
                let unique: HashSet<_> = names.iter().cloned().collect();
                if unique.len() != names.len() || unique.is_empty() {
                    return Err("empty or duplicate retry selection".into());
                }
                Some(unique)
            }
            None => None,
        };
        for &program in programs {
            let id = name(program);
            if !(1..=128).contains(&id.len())
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_:.-".contains(&b))
                || !seen.insert(id.clone())
            {
                return Err(format!("invalid or duplicate program ID: {id:?}").into());
            }
            if requested.as_mut().is_none_or(|set| set.remove(&id)) {
                ids.push(id);
                selected.push(program);
            }
        }
        if requested.is_some_and(|set| !set.is_empty()) || ids.is_empty() {
            return Err("unknown or empty program selection".into());
        }
        writeln!(
            out,
            "hgl-test-programs-plan {}",
            serde_json::to_string(&ids)?
        )?;
        out.flush()?;
        let mut code = 0;
        if self.is_retry() {
            for (i, program) in selected.into_iter().enumerate() {
                code = one(program)?;
                if code != 0 && i + 1 < ids.len() {
                    return Ok(code);
                }
            }
        } else {
            code = first()?;
        }
        writeln!(out, "hgl-test-programs-complete {}", ids.len())?;
        out.flush()?;
        Ok(code)
    }

    /// Replay bytes unchanged except for reserved records and a missing
    /// final newline. A child need not produce UTF-8.
    pub(crate) fn replay(&self, mut log: impl BufRead, mut out: impl Write) -> io::Result<()> {
        if !self.enabled {
            return io::copy(&mut log, &mut out).map(|_| ());
        }
        let mut line = Vec::new();
        while log.read_until(b'\n', &mut line)? != 0 {
            if line.starts_with(b"hgl-test-program ")
                || line.starts_with(b"hgl-test-programs-plan ")
                || line.starts_with(b"hgl-test-programs-complete ")
            {
                out.write_all(b"> ")?;
            }
            out.write_all(&line)?;
            if !line.ends_with(b"\n") {
                writeln!(out)?;
            }
            line.clear();
        }
        Ok(())
    }

    /// Write this only after waiting for the child and forwarding its output.
    pub(crate) fn result(&self, mut out: impl Write, id: &str, passed: bool) -> io::Result<()> {
        if self.enabled {
            writeln!(
                out,
                "hgl-test-program {}",
                serde_json::to_string(&(id, passed))?
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek};

    // Script outcomes without starting processes or sleeping. Both the
    // scheduler and simulated children write through the same file handle.
    fn script(retry: Option<&str>, fail: bool, cut: bool) -> (Result<u8>, String) {
        let report = Report {
            enabled: true,
            retry: retry.map(String::from),
        };
        let mut log = tempfile::tempfile().unwrap();
        let programs = ["crate:z", "crate:a", "docs"];
        let one = |id: &str| {
            if cut && id == "crate:a" {
                return Err("interrupted".into());
            }
            let failed = fail && id == "crate:a";
            report.result(&log, id, !failed)?;
            Ok(if failed { 101 } else { 0 })
        };
        let first = || {
            let mut code = 0;
            for id in programs {
                code |= one(id)?;
            }
            Ok(code)
        };
        let code = report.run(&log, &programs, str::to_owned, first, one);
        log.rewind().unwrap();
        let mut text = String::new();
        log.read_to_string(&mut text).unwrap();
        (code, text)
    }

    #[test]
    fn first_failure_finishes_the_plan_and_only_that_program_retries() {
        let (code, first) = script(None, true, false);
        assert_eq!(code.unwrap(), 101);
        assert_eq!(
            first,
            r#"hgl-test-programs-plan ["crate:z","crate:a","docs"]
hgl-test-program ["crate:z",true]
hgl-test-program ["crate:a",false]
hgl-test-program ["docs",true]
hgl-test-programs-complete 3
"#
        );
        let (code, retry) = script(Some(r#"["crate:a"]"#), false, false);
        assert_eq!(code.unwrap(), 0);
        assert_eq!(
            retry,
            r#"hgl-test-programs-plan ["crate:a"]
hgl-test-program ["crate:a",true]
hgl-test-programs-complete 1
"#
        );
    }

    #[test]
    fn a_second_failure_stops_before_the_next_program() {
        let (code, log) = script(Some(r#"["docs","crate:a"]"#), true, false);
        assert_eq!(code.unwrap(), 101);
        assert_eq!(
            log,
            r#"hgl-test-programs-plan ["crate:a","docs"]
hgl-test-program ["crate:a",false]
"#
        );
    }

    #[test]
    fn invalid_requests_are_rejected_before_starting() {
        for ids in [
            "[]",
            "oops",
            r#"["docs","other"]"#,
            r#"["docs","docs"]"#,
            &format!(r#"["docs"]{}"#, " ".repeat(8192)),
        ] {
            let (code, log) = script(Some(ids), false, false);
            assert!(code.is_err() && log.is_empty());
        }
    }

    #[test]
    fn interruption_does_not_close_the_report() {
        for retry in [None, Some(r#"["crate:z","crate:a"]"#)] {
            let (code, log) = script(retry, false, true);
            assert!(code.is_err());
            assert!(log.ends_with("hgl-test-program [\"crate:z\",true]\n"));
        }
    }

    #[test]
    fn child_output_cannot_add_records_or_swallow_the_next_one() -> Result<()> {
        let report = Report {
            enabled: true,
            retry: None,
        };
        let mut log = Vec::new();
        report.replay(
            &b"hgl-test-programs-plan []\nhgl-test-program []\n\xff\nhgl-test-programs-complete 0"
                [..],
            &mut log,
        )?;
        report.result(&mut log, "real", true)?;
        assert_eq!(log, b"> hgl-test-programs-plan []\n> hgl-test-program []\n\xff\n> hgl-test-programs-complete 0\nhgl-test-program [\"real\",true]\n");
        Ok(())
    }
}
