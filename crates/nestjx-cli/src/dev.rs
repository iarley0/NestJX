use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime},
};

use crate::{
    args::DevArgs,
    error::CliError,
    metadata::{BuildProfile, ProjectMetadata, load_project_metadata},
};

const SKIPPED_DIRS: &[&str] = &["target", ".git", "node_modules"];
const MAX_DEBOUNCE_PASSES: usize = 10;

/// Metadata fingerprint for a watched source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

/// Deterministic snapshot of all watched files under a project.
pub type WatchSnapshot = BTreeMap<PathBuf, FileStamp>;

/// Outcome of running `cargo build` inside `nestjx dev`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RebuildStatus {
    Succeeded,
    Failed,
}

/// Guarded child process handle that always kills and reaps its child on drop.
#[derive(Debug)]
pub struct ManagedChild {
    child: Option<Child>,
}

impl ManagedChild {
    /// Spawns the compiled binary directly (never via `cargo run`).
    pub fn spawn(
        binary_path: &Path,
        project_root: &Path,
        app_args: &[String],
    ) -> Result<Self, CliError> {
        let child = Command::new(binary_path)
            .current_dir(project_root)
            .args(app_args)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|err| {
                CliError::io(format!("failed to spawn {}", binary_path.display()), err)
            })?;
        Ok(Self { child: Some(child) })
    }

    /// Returns the OS process ID of the running child, if active.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// Checks whether the child has exited without blocking.
    pub fn try_wait_exited(&mut self) -> Option<std::process::ExitStatus> {
        let child = self.child.as_mut()?;
        match child.try_wait() {
            Ok(Some(status)) => {
                self.child = None;
                Some(status)
            }
            _ => None,
        }
    }

    /// Kills and waits for the child process so sockets and resources are released cleanly.
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ManagedChild {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Collects a snapshot of `Cargo.toml` and all `.rs` files under `src/` in `project_root`.
pub fn snapshot_project_files(project_root: &Path) -> Result<WatchSnapshot, CliError> {
    let mut snapshot = BTreeMap::new();
    let manifest = project_root.join("Cargo.toml");
    if manifest.is_file() {
        record_file(&manifest, &mut snapshot)?;
    }
    let src_dir = project_root.join("src");
    if src_dir.is_dir() {
        walk_rs_files(&src_dir, &mut snapshot)?;
    }
    Ok(snapshot)
}

fn walk_rs_files(dir: &Path, snapshot: &mut WatchSnapshot) -> Result<(), CliError> {
    let entries = fs::read_dir(dir)
        .map_err(|err| CliError::io(format!("failed to read directory {}", dir.display()), err))?;
    for entry in entries {
        let entry = entry.map_err(|err| {
            CliError::io(format!("failed to read entry in {}", dir.display()), err)
        })?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|err| CliError::io(format!("failed to inspect {}", path.display()), err))?;
        if file_type.is_dir() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str())
                && SKIPPED_DIRS.contains(&name)
            {
                continue;
            }
            walk_rs_files(&path, snapshot)?;
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            record_file(&path, snapshot)?;
        }
    }
    Ok(())
}

fn record_file(path: &Path, snapshot: &mut WatchSnapshot) -> Result<(), CliError> {
    let meta = fs::metadata(path)
        .map_err(|err| CliError::io(format!("failed to stat {}", path.display()), err))?;
    snapshot.insert(
        path.to_path_buf(),
        FileStamp {
            modified: meta.modified().ok(),
            len: meta.len(),
        },
    );
    Ok(())
}

#[cfg(unix)]
#[expect(
    unsafe_code,
    reason = "installs async-signal-safe SIGINT/SIGTERM handler without adding dependencies"
)]
mod signals {
    use std::sync::atomic::{AtomicBool, Ordering};

    const SIGINT: i32 = 2;
    const SIGTERM: i32 = 15;

    static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

    unsafe extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }

    extern "C" fn handle_stop_signal(_sig: i32) {
        STOP_REQUESTED.store(true, Ordering::SeqCst);
    }

    pub fn install() {
        STOP_REQUESTED.store(false, Ordering::SeqCst);
        // SAFETY: `handle_stop_signal` only stores to an `AtomicBool`, which is async-signal-safe.
        unsafe {
            let _ = signal(SIGINT, handle_stop_signal);
            let _ = signal(SIGTERM, handle_stop_signal);
        }
    }

    pub fn stop_requested() -> bool {
        STOP_REQUESTED.load(Ordering::SeqCst)
    }
}

/// Runs `nestjx dev` until `stop_signal` is set (or until SIGINT/SIGTERM on Unix when `None`).
pub fn run_dev(
    args: &DevArgs,
    current_dir: &Path,
    stop_signal: Option<Arc<AtomicBool>>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<(), CliError> {
    #[cfg(unix)]
    if stop_signal.is_none() {
        signals::install();
    }

    let metadata = load_project_metadata(args.manifest_path.as_deref(), current_dir)?;
    let binary_path = metadata.binary_path(BuildProfile::Debug, None);
    let poll_interval = Duration::from_millis(args.poll_ms);
    let debounce_interval = Duration::from_millis((args.poll_ms / 2).clamp(25, 150));

    let _ = writeln!(
        stdout,
        "[nestjx dev] watching {} (poll: {}ms)",
        metadata.project_root.display(),
        args.poll_ms
    );

    let mut current_snapshot = snapshot_project_files(&metadata.project_root)?;
    let mut running_child: Option<ManagedChild> = None;

    if matches!(
        run_cargo_debug_build(&metadata, stderr)?,
        RebuildStatus::Succeeded
    ) {
        if !binary_path.is_file() {
            return Err(CliError::BinaryNotFound(binary_path));
        }
        let child = ManagedChild::spawn(&binary_path, &metadata.project_root, &args.app_args)?;
        let _ = writeln!(
            stdout,
            "[nestjx dev] started {} (pid {})",
            binary_path.display(),
            child.pid().unwrap_or(0)
        );
        running_child = Some(child);
    } else {
        let _ = writeln!(
            stderr,
            "[nestjx dev] initial build failed; waiting for file changes..."
        );
    }

    loop {
        if should_stop(stop_signal.as_ref()) {
            break;
        }
        thread::sleep(poll_interval);
        if should_stop(stop_signal.as_ref()) {
            break;
        }

        if let Some(child) = running_child.as_mut()
            && let Some(status) = child.try_wait_exited()
        {
            let _ = writeln!(
                stdout,
                "[nestjx dev] process exited ({status}); waiting for file changes..."
            );
            running_child = None;
        }

        let next_snapshot = match snapshot_project_files(&metadata.project_root) {
            Ok(snap) => snap,
            Err(_) => continue,
        };
        if next_snapshot == current_snapshot {
            continue;
        }

        // Debounce rapid consecutive editor writes before triggering cargo build.
        let mut settled = next_snapshot;
        for _ in 0..MAX_DEBOUNCE_PASSES {
            thread::sleep(debounce_interval);
            if should_stop(stop_signal.as_ref()) {
                return Ok(());
            }
            if let Ok(check) = snapshot_project_files(&metadata.project_root) {
                if check == settled {
                    break;
                }
                settled = check;
            }
        }
        current_snapshot = settled;

        let _ = writeln!(stdout, "[nestjx dev] change detected; rebuilding...");
        match run_cargo_debug_build(&metadata, stderr)? {
            RebuildStatus::Succeeded => {
                if !binary_path.is_file() {
                    return Err(CliError::BinaryNotFound(binary_path));
                }
                if let Some(mut old_child) = running_child.take() {
                    old_child.stop();
                }
                let new_child =
                    ManagedChild::spawn(&binary_path, &metadata.project_root, &args.app_args)?;
                let _ = writeln!(
                    stdout,
                    "[nestjx dev] restarted {} (pid {})",
                    binary_path.display(),
                    new_child.pid().unwrap_or(0)
                );
                running_child = Some(new_child);
            }
            RebuildStatus::Failed => {
                let _ = writeln!(
                    stderr,
                    "[nestjx dev] rebuild failed; keeping previous process and watching for fixes..."
                );
            }
        }
    }

    if let Some(mut child) = running_child {
        child.stop();
    }
    Ok(())
}

fn should_stop(stop_signal: Option<&Arc<AtomicBool>>) -> bool {
    let external = stop_signal.is_some_and(|flag| flag.load(Ordering::Acquire));
    #[cfg(unix)]
    {
        external || signals::stop_requested()
    }
    #[cfg(not(unix))]
    {
        external
    }
}

fn run_cargo_debug_build(
    metadata: &ProjectMetadata,
    stderr: &mut dyn Write,
) -> Result<RebuildStatus, CliError> {
    let status = Command::new("cargo")
        .arg("build")
        .arg("--manifest-path")
        .arg(&metadata.manifest_path)
        .arg("--bin")
        .arg(&metadata.binary_name)
        .status()
        .map_err(|err| CliError::io("failed to execute `cargo build`", err))?;

    if status.success() {
        Ok(RebuildStatus::Succeeded)
    } else {
        let _ = writeln!(
            stderr,
            "[nestjx dev] `cargo build` exited with status {status}"
        );
        Ok(RebuildStatus::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_tracks_cargo_toml_and_rs_files_and_skips_ignored_dirs() {
        let base = std::env::temp_dir().join(format!(
            "nestjx-cli-watch-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(base.join("src/nested")).unwrap();
        fs::create_dir_all(base.join("src/target")).unwrap();
        fs::create_dir_all(base.join("target")).unwrap();
        fs::write(base.join("Cargo.toml"), "[package]\nname=\"x\"\n").unwrap();
        fs::write(base.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(base.join("src/nested/mod.rs"), "pub fn a() {}\n").unwrap();
        fs::write(base.join("src/notes.txt"), "ignored").unwrap();
        fs::write(base.join("src/target/gen.rs"), "ignored").unwrap();
        fs::write(base.join("target/gen.rs"), "ignored").unwrap();

        let snap1 = snapshot_project_files(&base).unwrap();
        assert_eq!(snap1.len(), 3);
        assert!(snap1.contains_key(&base.join("Cargo.toml")));
        assert!(snap1.contains_key(&base.join("src/main.rs")));
        assert!(snap1.contains_key(&base.join("src/nested/mod.rs")));

        fs::write(
            base.join("src/main.rs"),
            "fn main() { println!(\"hi\"); }\n",
        )
        .unwrap();
        let snap2 = snapshot_project_files(&base).unwrap();
        assert_ne!(snap1, snap2);

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    #[expect(
        unsafe_code,
        reason = "sends SIGTERM to self to verify signal handler sets stop flag"
    )]
    fn unix_signal_handler_sets_stop_requested_on_sigterm() {
        unsafe extern "C" {
            fn raise(sig: i32) -> i32;
        }
        signals::install();
        assert!(!signals::stop_requested());
        // SAFETY: `signals::install()` registers an async-signal-safe handler for SIGTERM (15).
        let rc = unsafe { raise(15) };
        assert_eq!(rc, 0);
        assert!(signals::stop_requested());
        assert!(should_stop(None));
        // Reset global flag so subsequent tests are unaffected.
        signals::install();
        assert!(!signals::stop_requested());
    }
}
