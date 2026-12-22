use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{
    args::BuildArgs,
    error::CliError,
    metadata::{BuildProfile, extract_target_triple, load_project_metadata},
};

const BYTES_PER_KIB: u128 = 1024;
const BYTES_PER_MIB: u128 = 1_048_576;

/// Artifact metadata reported by `nestjx build`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildArtifact {
    pub binary_path: PathBuf,
    pub size_bytes: u64,
}

/// Formats an exact byte count alongside integer-computed KiB and MiB values
/// (avoiding floating-point casts).
#[must_use]
pub fn format_binary_size(bytes: u64) -> String {
    let total = u128::from(bytes);
    let kib_hundredths = (total.saturating_mul(100)) / BYTES_PER_KIB;
    let mib_hundredths = (total.saturating_mul(100)) / BYTES_PER_MIB;
    format!(
        "{bytes} bytes ({}.{:02} KiB / {}.{:02} MiB)",
        kib_hundredths / 100,
        kib_hundredths % 100,
        mib_hundredths / 100,
        mib_hundredths % 100
    )
}

/// Compiles the optimized release binary and prints its exact path and size.
pub fn run_build(
    args: &BuildArgs,
    current_dir: &Path,
    stdout: &mut dyn Write,
) -> Result<BuildArtifact, CliError> {
    let metadata = load_project_metadata(args.manifest_path.as_deref(), current_dir)?;
    let target_triple = extract_target_triple(&args.extra_cargo_args);

    let mut cmd = Command::new("cargo");
    cmd.arg("build")
        .arg("--release")
        .arg("--manifest-path")
        .arg(&metadata.manifest_path)
        .arg("--bin")
        .arg(&metadata.binary_name)
        .args(&args.extra_cargo_args);

    let status = cmd
        .status()
        .map_err(|err| CliError::io("failed to execute `cargo build --release`", err))?;

    if !status.success() {
        return Err(CliError::CommandFailed {
            command: "cargo build --release".to_owned(),
            code: status.code(),
        });
    }

    let binary_path = metadata.binary_path(BuildProfile::Release, target_triple);
    if !binary_path.is_file() {
        return Err(CliError::BinaryNotFound(binary_path));
    }

    let size_bytes = fs::metadata(&binary_path)
        .map_err(|err| CliError::io(format!("failed to stat {}", binary_path.display()), err))?
        .len();

    let _ = writeln!(stdout, "Binary: {}", binary_path.display());
    let _ = writeln!(stdout, "Size:   {}", format_binary_size(size_bytes));

    Ok(BuildArtifact {
        binary_path,
        size_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes_with_integer_arithmetic() {
        assert_eq!(format_binary_size(0), "0 bytes (0.00 KiB / 0.00 MiB)");
        assert_eq!(
            format_binary_size(1_048_576),
            "1048576 bytes (1024.00 KiB / 1.00 MiB)"
        );
        assert_eq!(
            format_binary_size(7_864_320),
            "7864320 bytes (7680.00 KiB / 7.50 MiB)"
        );
    }
}
