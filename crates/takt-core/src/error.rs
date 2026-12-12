//! Error type shared by every layer.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("файловая ошибка: {0}")]
    Io(#[from] std::io::Error),

    #[error("ошибка данных: {0}")]
    Json(#[from] serde_json::Error),

    #[error("реестр {path}: {source}")]
    Registry {
        path: String,
        #[source]
        source: std::io::Error,
    },

    #[error("команда «{program}» завершилась с кодом {code}: {stderr}")]
    Command {
        program: String,
        code: i32,
        stderr: String,
    },

    #[error("{0}")]
    Message(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn msg(text: impl Into<String>) -> Self {
        Error::Message(text.into())
    }
}
