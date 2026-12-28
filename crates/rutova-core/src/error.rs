use std::fmt;

/// A product error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    message: String,
}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn msg(message: impl Into<String>) -> Self {
        Self::new(message)
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(message)
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn with_hint(self, hint: &str) -> Self {
        if hint.is_empty() {
            self
        } else {
            Self::new(format!("{} {}", self.message, hint))
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<&str> for Error {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for Error {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

#[cfg(feature = "windows-errors")]
impl From<windows_core::Error> for Error {
    fn from(error: windows_core::Error) -> Self {
        Self::new(format!("HRESULT={}", error.code().0 as u32))
    }
}
