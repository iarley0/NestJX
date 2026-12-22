use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nestjx_cli::{
    args::{BuildArgs, DevArgs},
    build::run_build,
    dev::run_dev,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> TestResult<Self> {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path = std::env::temp_dir().join(format!(
            "nestjx-cli-it-{label}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn nestjx_bin() -> &'static str {
    env!("CARGO_BIN_EXE_nestjx")
}

fn workspace_root() -> TestResult<PathBuf> {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or_else(|| "could not resolve workspace root".into())
}

fn write_tiny_std_crate(dir: &Path, name: &str, main_rs: &str) -> TestResult {
    fs::create_dir_all(dir.join("src"))?;
    fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[workspace]\n\n[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"
        ),
    )?;
    fs::write(dir.join("src/main.rs"), main_rs)?;
    Ok(())
}

fn wait_for_marker(path: &Path, expected_prefix: &str, timeout: Duration) -> TestResult<String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(content) = fs::read_to_string(path)
            && content.starts_with(expected_prefix)
        {
            return Ok(content);
        }
        thread::sleep(Duration::from_millis(40));
    }
    Err(format!(
        "timed out waiting for {} to start with `{expected_prefix}`; last content: {:?}",
        path.display(),
        fs::read_to_string(path)
    )
    .into())
}

#[test]
fn cli_binary_help_version_and_usage_errors() -> TestResult {
    let help = Command::new(nestjx_bin()).arg("--help").output()?;
    assert!(help.status.success());
    let stdout = String::from_utf8(help.stdout)?;
    assert!(stdout.contains("nestjx"));
    assert!(stdout.contains("new <app>"));
    assert!(stdout.contains("dev"));
    assert!(stdout.contains("build"));

    let version = Command::new(nestjx_bin()).arg("--version").output()?;
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8(version.stdout)?.trim(),
        concat!("nestjx ", env!("CARGO_PKG_VERSION"))
    );

    let bad = Command::new(nestjx_bin()).arg("unknown-cmd").output()?;
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unknown command"));
    Ok(())
}

#[test]
fn nestjx_new_scaffolds_project_validates_names_and_resolves_tiers() -> TestResult {
    let tmp = TempDirGuard::new("new")?;

    // 1. Auto-resolution via current_exe ancestor walk from a clean temp dir (zero flags).
    let auto_out = Command::new(nestjx_bin())
        .current_dir(tmp.path())
        .env_remove("NESTJX_WORKSPACE_DIR")
        .args(["new", "auto-app"])
        .output()?;
    assert!(
        auto_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&auto_out.stderr)
    );
    let auto_dir = tmp.path().join("auto-app");
    assert!(auto_dir.join(".gitignore").is_file());
    assert!(auto_dir.join("src/lib.rs").is_file());
    assert!(auto_dir.join("src/main.rs").is_file());
    assert!(auto_dir.join("tests/app_smoke.rs").is_file());

    let auto_toml = fs::read_to_string(auto_dir.join("Cargo.toml"))?;
    assert!(auto_toml.contains("[workspace]"));
    assert!(auto_toml.contains("edition = \"2024\""));
    assert!(auto_toml.contains("nestjx-native = { path = \""));
    assert!(auto_toml.contains("crates/nestjx-native\" }"));

    // 2. Refuses existing non-empty directory.
    let dup = Command::new(nestjx_bin())
        .current_dir(tmp.path())
        .args(["new", "auto-app"])
        .output()?;
    assert_eq!(dup.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&dup.stderr).contains("not empty"));

    // 3. Explicit --registry emits crates.io version even inside/near repo.
    let reg_out = Command::new(nestjx_bin())
        .current_dir(tmp.path())
        .args(["new", "reg-app", "--registry"])
        .output()?;
    assert!(reg_out.status.success());
    let reg_toml = fs::read_to_string(tmp.path().join("reg-app/Cargo.toml"))?;
    assert!(reg_toml.contains(concat!(
        "nestjx-native = \"",
        env!("CARGO_PKG_VERSION"),
        "\""
    )));

    // 4. Explicit --nestjx-path resolves workspace checkout.
    let path_out = Command::new(nestjx_bin())
        .current_dir(tmp.path())
        .args(["new", "local-app", "--nestjx-path"])
        .arg(workspace_root()?)
        .output()?;
    assert!(path_out.status.success());
    let local_toml = fs::read_to_string(tmp.path().join("local-app/Cargo.toml"))?;
    assert!(local_toml.contains("crates/nestjx-native\" }"));

    // 5. Rejects invalid app names.
    for invalid in ["../escape", "1numeric", "match", "bad/name"] {
        let out = Command::new(nestjx_bin())
            .current_dir(tmp.path())
            .args(["new", invalid])
            .output()?;
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected `{invalid}` to be rejected"
        );
    }
    Ok(())
}

#[test]
fn nestjx_build_compiles_release_binary_and_reports_exact_size() -> TestResult {
    let tmp = TempDirGuard::new("build")?;
    let crate_dir = tmp.path().join("tiny-release");
    write_tiny_std_crate(
        &crate_dir,
        "tiny-release",
        "fn main() { println!(\"ok\"); }\n",
    )?;

    let mut stdout = Vec::new();
    let artifact = run_build(
        &BuildArgs {
            manifest_path: Some(crate_dir.join("Cargo.toml")),
            extra_cargo_args: Vec::new(),
        },
        tmp.path(),
        &mut stdout,
    )?;

    assert!(artifact.binary_path.is_file());
    let actual_size = fs::metadata(&artifact.binary_path)?.len();
    assert_eq!(artifact.size_bytes, actual_size);
    assert!(actual_size > 0);

    let printed = String::from_utf8(stdout)?;
    assert!(printed.contains(&artifact.binary_path.display().to_string()));
    assert!(printed.contains(&format!("{actual_size} bytes")));
    assert!(printed.contains("KiB"));
    assert!(printed.contains("MiB"));
    Ok(())
}

#[test]
fn nestjx_dev_watches_rebuilds_restarts_and_recovers_from_compile_error() -> TestResult {
    let tmp = TempDirGuard::new("dev")?;
    let crate_dir = tmp.path().join("tiny-dev");
    let marker = tmp.path().join("marker.txt");
    let marker_str = marker.to_string_lossy().replace('\\', "/");

    let make_src = |tag: &str| {
        format!(
            r#"use std::{{fs, thread, time::Duration}};
fn main() {{
    fs::write("{marker_str}", format!("{tag}:{{}}", std::process::id())).unwrap();
    loop {{
        thread::sleep(Duration::from_millis(50));
    }}
}}
"#
        )
    };

    write_tiny_std_crate(&crate_dir, "tiny-dev", &make_src("v1"))?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_for_thread = Arc::clone(&stop);
    let manifest = crate_dir.join("Cargo.toml");
    let cwd = tmp.path().to_path_buf();

    let handle = thread::spawn(move || {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let res = run_dev(
            &DevArgs {
                manifest_path: Some(manifest),
                poll_ms: 50,
                app_args: Vec::new(),
            },
            &cwd,
            Some(stop_for_thread),
            &mut out,
            &mut err,
        );
        (
            res,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
        )
    });

    // Wait for initial v1 startup.
    let v1_content = wait_for_marker(&marker, "v1:", Duration::from_secs(30))?;
    let v1_pid: u32 = v1_content
        .strip_prefix("v1:")
        .ok_or("missing v1 prefix")?
        .trim()
        .parse()?;

    // Introduce a syntax error -> dev loop must log failure and keep watching without exiting.
    fs::write(crate_dir.join("src/main.rs"), "fn main( { broken")?;
    thread::sleep(Duration::from_millis(600));
    assert!(
        !handle.is_finished(),
        "nestjx dev should keep watching after a compile error"
    );

    // Fix source -> dev loop must rebuild, kill v1, and spawn v2 with a new PID.
    fs::write(crate_dir.join("src/main.rs"), make_src("v2"))?;
    let v2_content = wait_for_marker(&marker, "v2:", Duration::from_secs(30))?;
    let v2_pid: u32 = v2_content
        .strip_prefix("v2:")
        .ok_or("missing v2 prefix")?
        .trim()
        .parse()?;
    assert_ne!(v1_pid, v2_pid);

    // Signal clean shutdown and verify the loop exits cleanly.
    stop.store(true, Ordering::Release);
    let (res, out, err) = handle
        .join()
        .map_err(|_| "dev background thread panicked")?;
    assert!(res.is_ok(), "dev loop returned error: {res:?}\nerr: {err}");
    assert!(out.contains("started"), "stdout: {out}");
    assert!(out.contains("restarted"), "stdout: {out}");
    assert!(err.contains("rebuild failed"), "stderr: {err}");
    Ok(())
}
