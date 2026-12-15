use std::fmt;

/// Error type shared by the automation engine and its sub-engines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineError(pub String);

impl EngineError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for EngineError {}

impl From<String> for EngineError {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for EngineError {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<std::io::Error> for EngineError {
    fn from(value: std::io::Error) -> Self {
        Self(value.to_string())
    }
}

pub type Result<T> = std::result::Result<T, EngineError>;

/// Small helper for building formatted errors.
#[macro_export]
macro_rules! engine_err {
    ($($arg:tt)*) => {
        $crate::error::EngineError::new(format!($($arg)*))
    };
}
