pub mod args;
pub mod build;
pub mod dev;
pub mod error;
pub mod json;
pub mod metadata;
pub mod new;

use std::{
    io::{self, Write},
    path::Path,
    process::ExitCode,
};

use args::{Command, help_text, parse_args, version_text};
use build::run_build;
use dev::run_dev;
use error::{CliError, CliExit};
use new::{NewContext, scaffold_project};

/// Executes the CLI using `std::env::args()` and standard stdio streams.
pub fn run_from_env() -> ExitCode {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    let exit = match run_with_args(raw_args, &mut stdout, &mut stderr) {
        Ok(()) => CliExit::Success,
        Err(err) => {
            let _ = writeln!(stderr, "{err}");
            err.exit_code()
        }
    };
    ExitCode::from(exit as u8)
}

/// Parses and executes a CLI invocation against the provided output writers.
pub fn run_with_args<I, S>(
    args: I,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let command = parse_args(args)?;
    let current_dir = std::env::current_dir()
        .map_err(|err| CliError::io("failed to determine current working directory", err))?;
    execute_command(&command, &current_dir, stdout, stderr)
}

/// Dispatches an already-parsed [`Command`].
pub fn execute_command(
    command: &Command,
    current_dir: &Path,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), CliError> {
    match command {
        Command::Help(topic) => {
            let _ = write!(stdout, "{}", help_text(*topic));
            Ok(())
        }
        Command::Version => {
            let _ = writeln!(stdout, "{}", version_text());
            Ok(())
        }
        Command::New(new_args) => {
            let mut ctx = NewContext::from_env()?;
            ctx.current_dir = current_dir.to_path_buf();
            let _ = scaffold_project(new_args, &ctx, stdout)?;
            Ok(())
        }
        Command::Dev(dev_args) => run_dev(dev_args, current_dir, None, stdout, stderr),
        Command::Build(build_args) => {
            let _ = run_build(build_args, current_dir, stdout)?;
            Ok(())
        }
    }
}
