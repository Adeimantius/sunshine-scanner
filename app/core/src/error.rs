use thiserror::Error;

/// Errors raised by the core library. The HTTP layer maps these to JSON error bodies.
#[derive(Debug, Error)]
pub enum Error {
    /// The caller supplied something that is not acceptable. The message is shown to the user.
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Forbidden(String),
    /// An action needs a selected profile and none is selected.
    #[error("Choose a profile first.")]
    ProfileRequired,
    /// A data provider could not be reached or sent something unusable. The message is shown.
    #[error("{0}")]
    Upstream(String),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn validation(message: impl Into<String>) -> Self {
        Error::Validation(message.into())
    }
}
