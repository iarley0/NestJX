use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{
    error::CliError,
    json::{JsonValue, parse_json},
};

/// Build profile directory name inside Cargo's target directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildProfile {
    Debug,
    Release,
}

impl BuildProfile {
    #[must_use]
    pub const fn dir_name(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Release => "release",
        }
    }
}

/// Resolved Cargo project metadata needed by `nestjx dev` and `nestjx build`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMetadata {
    pub manifest_path: PathBuf,
    pub project_root: PathBuf,
    pub target_directory: PathBuf,
    pub package_name: String,
    pub binary_name: String,
}

impl ProjectMetadata {
    /// Computes the compiled binary path for the given profile and optional `--target` triple.
    #[must_use]
    pub fn binary_path(&self, profile: BuildProfile, target_triple: Option<&str>) -> PathBuf {
        let mut path = self.target_directory.clone();
        if let Some(triple) = target_triple {
            path.push(triple);
        }
        path.push(profile.dir_name());
        let suffix = match target_triple {
            Some(triple) if triple.contains("windows") => ".exe",
            Some(_) => "",
            None => std::env::consts::EXE_SUFFIX,
        };
        path.push(format!("{}{suffix}", self.binary_name));
        path
    }
}

/// Normalizes an optional `--manifest-path` argument into a concrete `Cargo.toml` path.
pub fn resolve_manifest_path(
    manifest_path: Option<&Path>,
    current_dir: &Path,
) -> Result<PathBuf, CliError> {
    let candidate = match manifest_path {
        Some(path) => {
            let joined = if path.is_absolute() {
                path.to_path_buf()
            } else {
                current_dir.join(path)
            };
            if joined.is_dir() {
                joined.join("Cargo.toml")
            } else {
                joined
            }
        }
        None => current_dir.join("Cargo.toml"),
    };
    if !candidate.is_file() {
        return Err(CliError::Metadata(format!(
            "Cargo.toml not found at {}",
            candidate.display()
        )));
    }
    fs::canonicalize(&candidate).map_err(|err| {
        CliError::io(
            format!("failed to canonicalize {}", candidate.display()),
            err,
        )
    })
}

/// Queries `cargo metadata --no-deps --format-version 1` to locate the target binary.
pub fn load_project_metadata(
    manifest_path: Option<&Path>,
    current_dir: &Path,
) -> Result<ProjectMetadata, CliError> {
    let resolved_manifest = resolve_manifest_path(manifest_path, current_dir)?;
    let mut cmd = Command::new("cargo");
    cmd.args(["metadata", "--no-deps", "--format-version", "1"])
        .arg("--manifest-path")
        .arg(&resolved_manifest);
    let output = cmd
        .output()
        .map_err(|err| CliError::io("failed to execute `cargo metadata`", err))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CliError::Metadata(format!(
            "`cargo metadata` failed: {}",
            stderr.trim()
        )));
    }
    let stdout = String::from_utf8(output.stdout).map_err(|err| {
        CliError::Metadata(format!("`cargo metadata` produced invalid UTF-8: {err}"))
    })?;
    parse_project_metadata(&stdout, &resolved_manifest)
}

/// Parses `cargo metadata --no-deps --format-version 1` JSON output.
pub fn parse_project_metadata(
    raw_json: &str,
    requested_manifest: &Path,
) -> Result<ProjectMetadata, CliError> {
    let root = parse_json(raw_json)
        .map_err(|err| CliError::Metadata(format!("failed to parse cargo metadata JSON: {err}")))?;

    let target_directory = root
        .get("target_directory")
        .and_then(JsonValue::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| {
            CliError::Metadata("cargo metadata missing `target_directory`".to_owned())
        })?;

    let packages = root
        .get("packages")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| CliError::Metadata("cargo metadata missing `packages`".to_owned()))?;

    let requested_canon =
        fs::canonicalize(requested_manifest).unwrap_or_else(|_| requested_manifest.to_path_buf());

    let selected = packages
        .iter()
        .find(|pkg| {
            pkg.get("manifest_path")
                .and_then(JsonValue::as_str)
                .map(PathBuf::from)
                .is_some_and(|p| {
                    fs::canonicalize(&p).unwrap_or(p) == requested_canon
                })
        })
        .or_else(|| {
            let mut bin_pkgs = packages.iter().filter(|pkg| !extract_bin_targets(pkg).is_empty());
            let first = bin_pkgs.next()?;
            if bin_pkgs.next().is_none() {
                Some(first)
            } else {
                None
            }
        })
        .ok_or_else(|| {
            CliError::Metadata(format!(
                "could not resolve a unique binary package for {}; pass --manifest-path pointing to a binary crate",
                requested_manifest.display()
            ))
        })?;

    let package_name = selected
        .get("name")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| CliError::Metadata("package missing `name`".to_owned()))?
        .to_owned();

    let manifest_path = selected
        .get("manifest_path")
        .and_then(JsonValue::as_str)
        .map(PathBuf::from)
        .ok_or_else(|| CliError::Metadata("package missing `manifest_path`".to_owned()))?;

    let project_root = manifest_path
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            CliError::Metadata(format!(
                "manifest path has no parent directory: {}",
                manifest_path.display()
            ))
        })?;

    let bin_targets = extract_bin_targets(selected);
    let binary_name = select_binary_name(selected, &package_name, &bin_targets)?;

    Ok(ProjectMetadata {
        manifest_path,
        project_root,
        target_directory,
        package_name,
        binary_name,
    })
}

fn extract_bin_targets(pkg: &JsonValue) -> Vec<String> {
    let Some(targets) = pkg.get("targets").and_then(JsonValue::as_array) else {
        return Vec::new();
    };
    let mut bins = Vec::new();
    for target in targets {
        let is_bin = target
            .get("kind")
            .and_then(JsonValue::as_array)
            .is_some_and(|kinds| kinds.iter().any(|k| k.as_str() == Some("bin")));
        if is_bin && let Some(name) = target.get("name").and_then(JsonValue::as_str) {
            bins.push(name.to_owned());
        }
    }
    bins
}

fn select_binary_name(
    pkg: &JsonValue,
    package_name: &str,
    bin_targets: &[String],
) -> Result<String, CliError> {
    if bin_targets.is_empty() {
        return Err(CliError::Metadata(format!(
            "package `{package_name}` defines no binary (`[[bin]]` or `src/main.rs`) target"
        )));
    }
    if let Some(default_run) = pkg.get("default_run").and_then(JsonValue::as_str)
        && bin_targets.iter().any(|bin| bin == default_run)
    {
        return Ok(default_run.to_owned());
    }
    if bin_targets.len() == 1 {
        return Ok(bin_targets[0].clone());
    }
    if let Some(matching) = bin_targets.iter().find(|bin| bin.as_str() == package_name) {
        return Ok(matching.clone());
    }
    Err(CliError::Metadata(format!(
        "package `{package_name}` defines multiple binary targets ({}); set `default-run` in Cargo.toml",
        bin_targets.join(", ")
    )))
}

/// Extracts `--target <triple>` or `--target=<triple>` from forwarded Cargo arguments.
#[must_use]
pub fn extract_target_triple(extra_args: &[String]) -> Option<&str> {
    let mut iter = extra_args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--target" {
            return iter.next().map(String::as_str);
        }
        if let Some(triple) = arg.strip_prefix("--target=")
            && !triple.is_empty()
        {
            return Some(triple);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_binary_package_metadata() {
        let raw = r#"{
            "target_directory": "/tmp/demo/target",
            "packages": [{
                "name": "demo-app",
                "manifest_path": "/tmp/demo/Cargo.toml",
                "default_run": null,
                "targets": [
                    {"kind": ["lib"], "name": "demo_app"},
                    {"kind": ["bin"], "name": "demo-app"}
                ]
            }]
        }"#;
        let meta = parse_project_metadata(raw, Path::new("/tmp/demo/Cargo.toml")).unwrap();
        assert_eq!(meta.package_name, "demo-app");
        assert_eq!(meta.binary_name, "demo-app");
        assert_eq!(meta.target_directory, PathBuf::from("/tmp/demo/target"));
        assert_eq!(
            meta.binary_path(BuildProfile::Release, Some("x86_64-pc-windows-msvc")),
            PathBuf::from("/tmp/demo/target/x86_64-pc-windows-msvc/release/demo-app.exe")
        );
        assert_eq!(
            meta.binary_path(BuildProfile::Debug, Some("x86_64-unknown-linux-gnu")),
            PathBuf::from("/tmp/demo/target/x86_64-unknown-linux-gnu/debug/demo-app")
        );
    }

    #[test]
    fn honors_default_run_with_multiple_bins() {
        let raw = r#"{
            "target_directory": "/tmp/demo/target",
            "packages": [{
                "name": "demo",
                "manifest_path": "/tmp/demo/Cargo.toml",
                "default_run": "server",
                "targets": [
                    {"kind": ["bin"], "name": "cli"},
                    {"kind": ["bin"], "name": "server"}
                ]
            }]
        }"#;
        let meta = parse_project_metadata(raw, Path::new("/tmp/demo/Cargo.toml")).unwrap();
        assert_eq!(meta.binary_name, "server");
    }

    #[test]
    fn extracts_target_triple_from_extra_args() {
        assert_eq!(
            extract_target_triple(&[
                "--locked".to_owned(),
                "--target".to_owned(),
                "x86_64-unknown-linux-musl".to_owned()
            ]),
            Some("x86_64-unknown-linux-musl")
        );
        assert_eq!(
            extract_target_triple(&["--target=aarch64-apple-darwin".to_owned()]),
            Some("aarch64-apple-darwin")
        );
        assert_eq!(extract_target_triple(&["--locked".to_owned()]), None);
    }
}
