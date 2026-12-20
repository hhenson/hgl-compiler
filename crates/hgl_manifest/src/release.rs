//! A release, `YEAR.MONTH.COUNT` (LIB-8, FND-12).

use std::fmt;

/// A release: three numbers, compared number by number, so `2026.12.10` is
/// later than `2026.12.9`.
///
/// A number has no sign and no leading zero, as in the workspace version,
/// which Cargo reads as a semantic version. The month is 1 to 12 and the
/// count is at least 1 (LIB-8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Release {
    /// The year.
    pub year: u64,
    /// The month.
    pub month: u64,
    /// The count of the release in that month.
    pub count: u64,
}

impl Release {
    /// Reads `YEAR.MONTH.COUNT`; anything else is `Err` with what is wrong.
    pub fn parse(text: &str) -> Result<Release, String> {
        let parts: Vec<&str> = text.split('.').collect();
        let [year, month, count] = parts.as_slice() else {
            return Err(format!(
                "`{text}` is not a release: expected three numbers, YEAR.MONTH.COUNT"
            ));
        };
        let number = |part: &str| -> Result<u64, String> {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            if !digits || (part.len() > 1 && part.starts_with('0')) {
                return Err(format!(
                    "`{text}` is not a release: `{part}` is not a number without a leading zero"
                ));
            }
            part.parse()
                .map_err(|_| format!("`{text}` is not a release: `{part}` is too large"))
        };
        let release = Release {
            year: number(year)?,
            month: number(month)?,
            count: number(count)?,
        };
        if !(1..=12).contains(&release.month) {
            return Err(format!(
                "`{text}` is not a release: the month `{month}` is not 1 to 12"
            ));
        }
        if release.count == 0 {
            return Err(format!(
                "`{text}` is not a release: the count is at least 1"
            ));
        }
        Ok(release)
    }
}

impl fmt::Display for Release {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.year, self.month, self.count)
    }
}

/// This compiler's own release: the workspace version, which `hgl --version`
/// prints (FND-12).
pub fn compiler_release() -> Release {
    // Every crate takes `version.workspace = true`, so this is that version.
    Release::parse(env!("CARGO_PKG_VERSION")).expect("the workspace version is YEAR.MONTH.COUNT")
}
