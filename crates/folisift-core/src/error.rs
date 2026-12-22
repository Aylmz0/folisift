use std::path::PathBuf;

/// Errors returned by the core crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid JSON in {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },

    #[error("invalid guide config {path}: {message}")]
    Config { path: PathBuf, message: String },

    #[error(
        "path escapes the workspace root {root}: {path}. Next: move or copy the file under \
         {root}/sources/ (read-only) or rerun with `--root <dir>` for a directory that contains \
         it; writes stay under guides/, output/ and data/"
    )]
    PathEscape { root: PathBuf, path: PathBuf },

    #[error("writes are not allowed under {path}; writable roots are guides/, output/ and data/")]
    ReadOnly { path: PathBuf },

    #[error("guide not found: {slug}")]
    GuideNotFound { slug: String },

    #[error("source {value:?} not found; accepted forms: sources/<name>.pdf, <name>.pdf, <name>")]
    SourceNotFound { value: String },

    #[error("invalid slug: {slug}")]
    InvalidSlug { slug: String },

    #[error("invalid target page range: {range}")]
    InvalidTargetPages { range: String },

    #[error("unsupported guide schema version: {version}")]
    UnsupportedSchema { version: u32 },
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Error {
    Error::Io {
        path: path.into(),
        source,
    }
}
