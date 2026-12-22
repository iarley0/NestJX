use std::path::PathBuf;

use crate::error::CliError;

/// Default polling interval (in milliseconds) for `nestjx dev`.
pub const DEFAULT_DEV_POLL_MS: u64 = 250;

/// Controls how `nestjx new` resolves the `nestjx-native` dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NestJxSourceOverride {
    /// Use the 4-tier automatic resolution (`NESTJX_WORKSPACE_DIR` -> exe ancestors -> cwd ancestors -> crates.io).
    Auto,
    /// Force a crates.io registry version (`nestjx-native = "<version>"`).
    Registry,
    /// Use an explicit local workspace or crate directory path.
    LocalPath(PathBuf),
}

/// Arguments for `nestjx new`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewArgs {
    pub app_name: String,
    pub source_override: NestJxSourceOverride,
}

/// Arguments for `nestjx dev`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevArgs {
    pub manifest_path: Option<PathBuf>,
    pub poll_ms: u64,
    pub app_args: Vec<String>,
}

/// Arguments for `nestjx build`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildArgs {
    pub manifest_path: Option<PathBuf>,
    pub extra_cargo_args: Vec<String>,
}

/// Which help screen to print.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpTopic {
    Root,
    New,
    Dev,
    Build,
}

/// Parsed CLI command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help(HelpTopic),
    Version,
    New(NewArgs),
    Dev(DevArgs),
    Build(BuildArgs),
}

/// Parses CLI arguments (excluding argv[0]).
pub fn parse_args<I, S>(iter: I) -> Result<Command, CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args: Vec<String> = iter.into_iter().map(Into::into).collect();
    let Some(first) = args.first().map(String::as_str) else {
        return Ok(Command::Help(HelpTopic::Root));
    };

    match first {
        "-h" | "--help" | "help" => {
            let topic = match args.get(1).map(String::as_str) {
                Some("new") => HelpTopic::New,
                Some("dev") => HelpTopic::Dev,
                Some("build") => HelpTopic::Build,
                None => HelpTopic::Root,
                Some(unknown) => {
                    return Err(CliError::Usage(format!(
                        "unknown command `{unknown}`; run `nestjx --help` for usage"
                    )));
                }
            };
            Ok(Command::Help(topic))
        }
        "-V" | "--version" => {
            if args.len() > 1 {
                return Err(CliError::Usage(
                    "`--version` does not accept additional arguments".to_owned(),
                ));
            }
            Ok(Command::Version)
        }
        "new" => parse_new_args(&args[1..]),
        "dev" => parse_dev_args(&args[1..]),
        "build" => parse_build_args(&args[1..]),
        other => Err(CliError::Usage(format!(
            "unknown command `{other}`; expected `new`, `dev`, or `build` (try `nestjx --help`)"
        ))),
    }
}

fn parse_new_args(args: &[String]) -> Result<Command, CliError> {
    let mut app_name: Option<String> = None;
    let mut source_override = NestJxSourceOverride::Auto;
    let mut idx = 0;

    while idx < args.len() {
        let arg = args[idx].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help(HelpTopic::New)),
            "--registry" => {
                if matches!(source_override, NestJxSourceOverride::LocalPath(_)) {
                    return Err(CliError::Usage(
                        "`--registry` cannot be combined with `--nestjx-path`".to_owned(),
                    ));
                }
                source_override = NestJxSourceOverride::Registry;
                idx += 1;
            }
            "--nestjx-path" => {
                if matches!(source_override, NestJxSourceOverride::Registry) {
                    return Err(CliError::Usage(
                        "`--nestjx-path` cannot be combined with `--registry`".to_owned(),
                    ));
                }
                let value = args.get(idx + 1).ok_or_else(|| {
                    CliError::Usage("`--nestjx-path` requires a directory path".to_owned())
                })?;
                source_override = NestJxSourceOverride::LocalPath(PathBuf::from(value));
                idx += 2;
            }
            _ if arg.starts_with("--nestjx-path=") => {
                if matches!(source_override, NestJxSourceOverride::Registry) {
                    return Err(CliError::Usage(
                        "`--nestjx-path` cannot be combined with `--registry`".to_owned(),
                    ));
                }
                let value = arg.trim_start_matches("--nestjx-path=");
                if value.is_empty() {
                    return Err(CliError::Usage(
                        "`--nestjx-path` requires a non-empty directory path".to_owned(),
                    ));
                }
                source_override = NestJxSourceOverride::LocalPath(PathBuf::from(value));
                idx += 1;
            }
            _ if arg.starts_with('-') => {
                return Err(CliError::Usage(format!(
                    "unknown option `{arg}` for `nestjx new` (try `nestjx new --help`)"
                )));
            }
            _ => {
                if app_name.is_some() {
                    return Err(CliError::Usage(format!(
                        "unexpected positional argument `{arg}`; `nestjx new` takes a single <app> name"
                    )));
                }
                app_name = Some(arg.to_owned());
                idx += 1;
            }
        }
    }

    let Some(app_name) = app_name else {
        return Err(CliError::Usage(
            "missing required <app> name (usage: nestjx new <app>)".to_owned(),
        ));
    };

    Ok(Command::New(NewArgs {
        app_name,
        source_override,
    }))
}

fn parse_dev_args(args: &[String]) -> Result<Command, CliError> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut poll_ms = DEFAULT_DEV_POLL_MS;
    let mut app_args = Vec::new();
    let mut idx = 0;

    while idx < args.len() {
        let arg = args[idx].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help(HelpTopic::Dev)),
            "--" => {
                app_args.extend_from_slice(&args[idx + 1..]);
                break;
            }
            "--manifest-path" => {
                let value = args.get(idx + 1).ok_or_else(|| {
                    CliError::Usage("`--manifest-path` requires a path".to_owned())
                })?;
                manifest_path = Some(PathBuf::from(value));
                idx += 2;
            }
            _ if arg.starts_with("--manifest-path=") => {
                let value = arg.trim_start_matches("--manifest-path=");
                if value.is_empty() {
                    return Err(CliError::Usage(
                        "`--manifest-path` requires a non-empty path".to_owned(),
                    ));
                }
                manifest_path = Some(PathBuf::from(value));
                idx += 1;
            }
            "--poll-ms" => {
                let value = args.get(idx + 1).ok_or_else(|| {
                    CliError::Usage("`--poll-ms` requires a positive integer".to_owned())
                })?;
                poll_ms = parse_poll_ms(value)?;
                idx += 2;
            }
            _ if arg.starts_with("--poll-ms=") => {
                let value = arg.trim_start_matches("--poll-ms=");
                poll_ms = parse_poll_ms(value)?;
                idx += 1;
            }
            other => {
                return Err(CliError::Usage(format!(
                    "unexpected argument `{other}` for `nestjx dev` (pass app args after `--`)"
                )));
            }
        }
    }

    Ok(Command::Dev(DevArgs {
        manifest_path,
        poll_ms,
        app_args,
    }))
}

fn parse_poll_ms(raw: &str) -> Result<u64, CliError> {
    let parsed: u64 = raw.parse().map_err(|_| {
        CliError::Usage(format!(
            "invalid `--poll-ms` value `{raw}`; expected a positive integer"
        ))
    })?;
    if parsed == 0 {
        return Err(CliError::Usage(
            "`--poll-ms` must be greater than 0".to_owned(),
        ));
    }
    Ok(parsed)
}

fn parse_build_args(args: &[String]) -> Result<Command, CliError> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut extra_cargo_args = Vec::new();
    let mut idx = 0;

    while idx < args.len() {
        let arg = args[idx].as_str();
        match arg {
            "-h" | "--help" => return Ok(Command::Help(HelpTopic::Build)),
            "--" => {
                extra_cargo_args.extend_from_slice(&args[idx + 1..]);
                break;
            }
            "--manifest-path" => {
                let value = args.get(idx + 1).ok_or_else(|| {
                    CliError::Usage("`--manifest-path` requires a path".to_owned())
                })?;
                manifest_path = Some(PathBuf::from(value));
                idx += 2;
            }
            _ if arg.starts_with("--manifest-path=") => {
                let value = arg.trim_start_matches("--manifest-path=");
                if value.is_empty() {
                    return Err(CliError::Usage(
                        "`--manifest-path` requires a non-empty path".to_owned(),
                    ));
                }
                manifest_path = Some(PathBuf::from(value));
                idx += 1;
            }
            other => {
                return Err(CliError::Usage(format!(
                    "unexpected argument `{other}` for `nestjx build` (pass extra cargo args after `--`)"
                )));
            }
        }
    }

    Ok(Command::Build(BuildArgs {
        manifest_path,
        extra_cargo_args,
    }))
}

/// Returns human-readable help text for the requested topic.
#[must_use]
pub const fn help_text(topic: HelpTopic) -> &'static str {
    match topic {
        HelpTopic::Root => concat!(
            "nestjx ",
            env!("CARGO_PKG_VERSION"),
            " - CLI for pure-Rust NestJX applications\n\n",
            "USAGE:\n",
            "  nestjx <command> [options]\n\n",
            "COMMANDS:\n",
            "  new <app>    Scaffold a standalone pure-Rust NestJX application\n",
            "  dev          Watch .rs and Cargo.toml files, rebuild, and restart the binary\n",
            "  build        Compile an optimized release binary and report its path and size\n\n",
            "OPTIONS:\n",
            "  -h, --help       Show help information\n",
            "  -V, --version    Show version information\n"
        ),
        HelpTopic::New => concat!(
            "Scaffold a standalone pure-Rust NestJX application\n\n",
            "USAGE:\n",
            "  nestjx new <app> [--nestjx-path <dir> | --registry]\n\n",
            "OPTIONS:\n",
            "  --nestjx-path <dir>    Resolve `nestjx-native` from a local NestJX workspace or crate dir\n",
            "  --registry             Emit a crates.io version dependency instead of local path resolution\n",
            "  -h, --help             Show help information\n"
        ),
        HelpTopic::Dev => concat!(
            "Watch Rust sources and restart the compiled debug binary on save\n\n",
            "USAGE:\n",
            "  nestjx dev [--manifest-path <path>] [--poll-ms <ms>] [-- <app-args>...]\n\n",
            "OPTIONS:\n",
            "  --manifest-path <path>    Path to Cargo.toml (defaults to ./Cargo.toml)\n",
            "  --poll-ms <ms>            Filesystem poll interval in milliseconds (default: 250)\n",
            "  -h, --help                Show help information\n"
        ),
        HelpTopic::Build => concat!(
            "Build an optimized release binary and print its exact path and size\n\n",
            "USAGE:\n",
            "  nestjx build [--manifest-path <path>] [-- <extra-cargo-args>...]\n\n",
            "OPTIONS:\n",
            "  --manifest-path <path>    Path to Cargo.toml (defaults to ./Cargo.toml)\n",
            "  -h, --help                Show help information\n"
        ),
    }
}

/// Returns the `--version` output line.
#[must_use]
pub const fn version_text() -> &'static str {
    concat!("nestjx ", env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_root_help_and_version() {
        assert_eq!(
            parse_args::<_, &str>([]).unwrap(),
            Command::Help(HelpTopic::Root)
        );
        assert_eq!(
            parse_args(["--help"]).unwrap(),
            Command::Help(HelpTopic::Root)
        );
        assert_eq!(
            parse_args(["help", "dev"]).unwrap(),
            Command::Help(HelpTopic::Dev)
        );
        assert_eq!(parse_args(["-V"]).unwrap(), Command::Version);
        assert!(parse_args(["--version", "extra"]).is_err());
    }

    #[test]
    fn parses_new_options_and_rejects_conflicts() {
        assert_eq!(
            parse_args(["new", "my-app"]).unwrap(),
            Command::New(NewArgs {
                app_name: "my-app".to_owned(),
                source_override: NestJxSourceOverride::Auto,
            })
        );
        assert_eq!(
            parse_args(["new", "my-app", "--registry"]).unwrap(),
            Command::New(NewArgs {
                app_name: "my-app".to_owned(),
                source_override: NestJxSourceOverride::Registry,
            })
        );
        assert_eq!(
            parse_args(["new", "my-app", "--nestjx-path", "/opt/nestjx"]).unwrap(),
            Command::New(NewArgs {
                app_name: "my-app".to_owned(),
                source_override: NestJxSourceOverride::LocalPath(PathBuf::from("/opt/nestjx")),
            })
        );
        assert!(parse_args(["new", "my-app", "--registry", "--nestjx-path", "/opt"]).is_err());
        assert!(parse_args(["new"]).is_err());
    }

    #[test]
    fn parses_dev_and_build_passthrough_args() {
        assert_eq!(
            parse_args([
                "dev",
                "--manifest-path",
                "app/Cargo.toml",
                "--poll-ms",
                "100",
                "--",
                "--port",
                "4000"
            ])
            .unwrap(),
            Command::Dev(DevArgs {
                manifest_path: Some(PathBuf::from("app/Cargo.toml")),
                poll_ms: 100,
                app_args: vec!["--port".to_owned(), "4000".to_owned()],
            })
        );
        assert!(parse_args(["dev", "--poll-ms", "0"]).is_err());
        assert_eq!(
            parse_args(["build", "--manifest-path=app/Cargo.toml", "--", "--locked"]).unwrap(),
            Command::Build(BuildArgs {
                manifest_path: Some(PathBuf::from("app/Cargo.toml")),
                extra_cargo_args: vec!["--locked".to_owned()],
            })
        );
    }
}
