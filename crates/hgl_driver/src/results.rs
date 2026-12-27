//! What an executable of tests recorded of each test it ran: the results
//! file the runtime library's test host writes (`hglrt/host.h`).
//!
//! Each line is `start N`, `passed N`, `failed N LINE TEXT` or
//! `difference N LINE TEXT` (unequal traces, TST-4), or `unloaded N TEXT`, where `N` is the test's position among those the
//! executable was asked to run; and, where the runs are recorded, one of a
//! run's, `eval N LINE`, `cell N TIME TEXT`, `ended N` or `broke N CODE`. The
//! results are a file, and not what the
//! executable prints, so that nothing a program or hgraph prints can be
//! taken for an outcome.

/// What a results file says of one test of the plan.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Recorded {
    /// True once a `start` line names it.
    pub started: bool,
    /// What the last line that names it with an outcome says, if one
    /// does.
    pub said: Option<Said>,
    /// The lines of its runs, each without the test's number.
    pub runs: Vec<String>,
}

/// An outcome a results file gives a test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// `passed N`: it ran to its end.
    Passed,
    /// `failed N LINE TEXT`: it failed in the statement that starts at
    /// or before `line` of the file its test is written in; `None`
    /// where the line is not a number.
    Failed {
        /// The line, counted from 1; 0 where the host did not know.
        line: Option<usize>,
        /// Whether the test compared unequal traces (TST-4).
        difference: bool,
        /// What the host said, with the protocol's escapes undone.
        message: String,
    },
    /// `unloaded N TEXT`: it could not be found or loaded, with why.
    Unloaded(String),
}

/// What `recorded`, the text of a results file, says of each of the
/// `count` tests of its plan, in the plan's order. Only complete lines
/// that name a test of the plan and say something known count. Of the
/// lines that name a test with an outcome the last one counts.
pub fn read_results(recorded: &str, count: usize) -> Vec<Recorded> {
    read_results_bytes(recorded.as_bytes(), count)
}

/// Reads each complete line on its own, so a cut UTF-8 character at the
/// end of the file cannot discard the lines that came before it.
pub(crate) fn read_results_bytes(recorded: &[u8], count: usize) -> Vec<Recorded> {
    let mut read = vec![Recorded::default(); count];
    for line in recorded.split_inclusive(|&byte| byte == b'\n') {
        let Some(line) = line.strip_suffix(b"\n") else {
            break;
        };
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let mut parts = line.splitn(3, ' ');
        let (Some(what), Some(number)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Some(number) = number.parse::<usize>().ok().filter(|&n| n < count) else {
            continue;
        };
        let rest = parts.next().unwrap_or("");
        match what {
            "start" => read[number].started = true,
            "eval" | "cell" | "ended" | "broke" => read[number].runs.push(if rest.is_empty() {
                what.to_string()
            } else {
                format!("{what} {rest}")
            }),
            "passed" => read[number].said = Some(Said::Passed),
            "failed" | "difference" => {
                let (line, text) = rest.split_once(' ').unwrap_or((rest, ""));
                read[number].said = Some(Said::Failed {
                    difference: what == "difference",
                    line: line.parse::<usize>().ok(),
                    message: unescaped(text),
                });
            }
            "unloaded" => read[number].said = Some(Said::Unloaded(unescaped(rest))),
            _ => {}
        }
    }
    read
}

/// The text the host wrote with `\\`, `\n` and `\r` for a backslash,
/// a line feed and a carriage return.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        match characters.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Recorded, Said, read_results, unescaped};

    #[test]
    fn the_hosts_text_reads_back() {
        assert_eq!(unescaped(r"a\\b\nc\rd"), "a\\b\nc\rd");
        // A backslash the host would not write is kept.
        assert_eq!(unescaped(r"end\"), "end\\");
    }

    /// Each test's last outcome counts; a line naming no test of the
    /// plan is passed over.
    #[test]
    fn a_results_file_reads_back() {
        let recorded = "start 0\neval 0 4\ncell 0 0 7 \nended 0\npassed 0\n\
                        start 1\nfailed 1 12 a\\nb\nstart 2\nunloaded 9 x\n";
        assert_eq!(
            read_results(recorded, 3),
            [
                Recorded {
                    started: true,
                    said: Some(Said::Passed),
                    runs: vec!["eval 4".into(), "cell 0 7 ".into(), "ended".into()],
                },
                Recorded {
                    started: true,
                    said: Some(Said::Failed {
                        difference: false,
                        line: Some(12),
                        message: "a\nb".to_string(),
                    }),
                    runs: Vec::new(),
                },
                Recorded {
                    started: true,
                    said: None,
                    runs: Vec::new(),
                },
            ]
        );
    }

    #[test]
    fn a_short_outcome_cannot_change_an_earlier_test() {
        let mut recorded = String::from("start 0\npassed 0\nstart 1\nfailed 1 52 boom\n");
        for number in 2..10 {
            use std::fmt::Write as _;
            writeln!(recorded, "start {number}\npassed {number}").unwrap();
        }
        recorded.push_str("start 10\npassed 1");
        let mut expected = read_results(&recorded, 11);
        assert_eq!(
            expected[1].said,
            Some(Said::Failed {
                difference: false,
                line: Some(52),
                message: "boom".to_string(),
            })
        );
        assert!(expected[10].started);
        assert_eq!(expected[10].said, None);

        recorded.push_str("0\n");
        expected[10].said = Some(Said::Passed);
        assert_eq!(read_results(&recorded, 11), expected);
    }
}
