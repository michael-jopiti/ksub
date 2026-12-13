use std::fmt;
use thiserror::Error;

/// Where an option came from: script line, env var or command line. `line == 0` means no line.
#[derive(Debug, Clone)]
pub struct Loc {
    pub file: String,
    pub line: usize,
}

impl Loc {
    pub fn new(file: &str, line: usize) -> Self {
        Loc {
            file: file.into(),
            line,
        }
    }
}

impl fmt::Display for Loc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 {
            write!(f, "{}", self.file)
        } else {
            write!(f, "{}:{}", self.file, self.line)
        }
    }
}

#[derive(Debug, Error)]
#[error("{loc}: {msg}")]
pub struct KsubError {
    pub loc: Loc,
    pub msg: String,
}

impl KsubError {
    pub fn new(loc: &Loc, msg: impl Into<String>) -> Self {
        KsubError {
            loc: loc.clone(),
            msg: msg.into(),
        }
    }
}
