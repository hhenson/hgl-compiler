//! The refusals and warnings of reading a manifest or a lock, each naming the
//! file and the key.

use std::fmt;
use std::path::{Path, PathBuf};

/// A refusal: the file, the key in it, and what is wrong.
///
/// The compiler's catalogue has no code for these yet, so a caller that
/// reports one as a diagnostic marks it local.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// The file that is refused.
    pub file: PathBuf,
    /// The dotted key inside the file, such as `dependencies.pricing.git`;
    /// `None` where the whole file is at fault.
    pub key: Option<String>,
    /// What is wrong, in one sentence.
    pub message: String,
}

impl Error {
    /// A refusal of `key` in `file`.
    pub(crate) fn new(file: &Path, key: Option<&str>, message: impl Into<String>) -> Self {
        Error {
            file: file.to_path_buf(),
            key: key.map(str::to_owned),
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.key {
            Some(key) => write!(f, "{}: `{key}`: {}", self.file.display(), self.message),
            None => write!(f, "{}: {}", self.file.display(), self.message),
        }
    }
}

// Lets a caller use `?` into a `Box<dyn std::error::Error>`.
impl std::error::Error for Error {}

/// A key the compiler does not know (LIB-6): it is ignored and reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// The file that holds the key.
    pub file: PathBuf,
    /// The dotted key, such as `dependencies.lib.future`.
    pub key: String,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: warning: unknown key `{}` is ignored",
            self.file.display(),
            self.key
        )
    }
}

/// The file being read and the warnings found so far.
pub(crate) struct Reader<'a> {
    /// The file being read.
    pub file: &'a Path,
    /// Unknown keys met so far, in key order (the TOML table is sorted).
    pub warnings: Vec<Warning>,
}

impl<'a> Reader<'a> {
    /// A reader of `file` with no warnings.
    pub fn new(file: &'a Path) -> Self {
        Reader {
            file,
            warnings: Vec::new(),
        }
    }

    /// A refusal of `key`.
    pub fn refuse(&self, key: &str, message: impl Into<String>) -> Error {
        Error::new(self.file, Some(key), message)
    }

    /// Records an unknown key.
    pub fn unknown(&mut self, key: String) {
        self.warnings.push(Warning {
            file: self.file.to_path_buf(),
            key,
        });
    }
}
