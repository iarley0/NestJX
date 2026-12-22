use std::{fmt, io, path::PathBuf};

/// Exit codes returned by the `nestjx` CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliExit {
    Success = 0,
    RuntimeError = 1,
    UsageError = 2,
}

/// Errors produced by `nestjx` CLI parsing and commands.
#[derive(Debug)]
pub enum CliError {
    Usage(String),
    Io { context: String, source: io::Error },
    Validation(String),
    Metadata(String),
    CommandFailed { command: String, code: Option<i32> },
    BinaryNotFound(PathBuf),
}

impl CliError {
    #[must_use]
    pub fn io(context: impl Into<String>, source: io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }

    #[must_use]
    pub const fn exit_code(&self) -> CliExit {
        match self {
            Self::Usage(_) => CliExit::UsageError,
            Self::Io { .. }
            | Self::Validation(_)
            | Self::Metadata(_)
            | Self::CommandFailed { .. }
            | Self::BinaryNotFound(_) => CliExit::RuntimeError,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(msg) => write!(f, "error: {msg}"),
            Self::Io { context, source } => write!(f, "error: {context}: {source}"),
            Self::Validation(msg) => write!(f, "error: {msg}"),
            Self::Metadata(msg) => write!(f, "error: {msg}"),
            Self::CommandFailed { command, code } => match code {
                Some(status) => write!(f, "error: `{command}` failed with exit code {status}"),
                None => write!(f, "error: `{command}` terminated by signal"),
            },
            Self::BinaryNotFound(path) => {
                write!(f, "error: compiled binary not found at {}", path.display())
            }
        }
    }
}

impl std::error::Error for CliError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
